//! UI Automation fragment navigation, hit testing, and stable element generation.
//! Window and popup activation remains with the runner. Workers only inspect
//! the published semantic tree and enqueue validated actions.
use crate::platform::{
    accessibility::Request,
    windowing::win32::accessibility::{
        array::Array,
        context::{Context, Snapshot, unavailable},
        patterns,
        text::TextEdit,
    },
};
use accesskit::{Action, ActionData, ActionRequest, Point};
use accesskit_consumer::{
    FilterResult, FullNodeId, NodeRef, common_filter, common_filter_with_root_exception,
};
use std::sync::{Arc, Weak};
use windows::{
    Win32::{
        System::{Com::SAFEARRAY, Variant::VARIANT},
        UI::Accessibility::{self as uia, *},
    },
    core::{BSTR, Error, HRESULT, IUnknown, Result, implement},
};

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderSimple2,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IToggleProvider,
    IInvokeProvider,
    IValueProvider,
    IRangeValueProvider,
    IScrollItemProvider,
    ISelectionItemProvider,
    ISelectionProvider,
    TextEdit,
    ITextProvider,
    ITextChildProvider,
    IExpandCollapseProvider,
    IWindowProvider
)]
pub(crate) struct Element {
    pub(crate) context: Weak<Context>,
    pub(crate) id: FullNodeId,
    pub(crate) generation: Arc<()>,
    serial: u64,
    is_root: bool,
}

impl Element {
    pub(crate) fn new(context: Weak<Context>, id: FullNodeId, serial: u64, is_root: bool) -> Self {
        Self {
            context,
            id,
            serial,
            is_root,
            generation: Arc::new(()),
        }
    }

    pub(crate) fn read<T>(
        &self,
        f: impl FnOnce(NodeRef<'_>, &Snapshot, &Arc<Context>) -> Result<T>,
    ) -> Result<T> {
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        let state = context.state.read().expect("accessibility tree poisoned");
        let node = state
            .tree
            .state()
            .node_by_id(self.id)
            .ok_or_else(unavailable)?;
        if !context.current(self.id, &self.generation) {
            return Err(unavailable());
        }
        f(node, &state, &context)
    }

    pub(crate) fn action(&self, action: Action, data: Option<ActionData>) -> Result<()> {
        let (sink, request) = self.read(|node, _, context| {
            let node = if action == Action::ShowContextMenu {
                // A caption can borrow its menu from a containing control.
                // Walk the same parents as UIA navigation and enqueue once.
                std::iter::successors(Some(node), |n| {
                    n.filtered_parent(&common_filter_with_root_exception)
                })
                .find(|n| !n.is_disabled() && n.supports_action(action, &common_filter))
                .ok_or(HRESULT(UIA_E_INVALIDOPERATION as i32))?
            } else {
                node
            };

            if node.is_disabled() {
                return Err(HRESULT(UIA_E_ELEMENTNOTENABLED as i32).into());
            }
            let (target_node, target_tree) = node.locate();
            Ok((
                context.requests.clone(),
                ActionRequest {
                    action,
                    data,
                    target_node,
                    target_tree,
                },
            ))
        })?;
        sink(Request::Action(request));
        Ok(())
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.read(|node, _, _| self.pattern(node, pattern))
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.read(|node, state, context| {
            if id == UIA_IsOffscreenPropertyId {
                return Ok(state.visibility.offscreen(node.id()).into());
            }
            if id == UIA_NativeWindowHandlePropertyId && node.is_root() {
                return Ok((context.hwnd().0 as i32).into());
            }
            if id == UIA_ControllerForPropertyId {
                let targets = node
                    .controls()
                    .filter(|n| common_filter(n) == FilterResult::Include)
                    .map(|n| context.element(n.id()).into_interface())
                    .collect::<Vec<_>>();
                return Array::relation(&targets);
            }
            if id == UIA_ProviderDescriptionPropertyId {
                let tree = state.tree.state();
                let mut description = tree.toolkit_name().to_owned();
                if let Some(version) = tree.toolkit_version() {
                    description.push(' ');
                    description.push_str(version);
                }
                return Ok(BSTR::from(description.as_str()).into());
            }
            if id == UIA_FrameworkIdPropertyId {
                return Ok(BSTR::from(state.tree.state().toolkit_name()).into());
            }
            patterns::property(&node, id)
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        let hwnd = self.read(|node, _, context| {
            node.is_root()
                .then(|| context.hwnd())
                .ok_or_else(Error::empty)
        })?;
        // SAFETY: UIA validates this native handle. No tree lock crosses the call.
        unsafe { UiaHostProviderFromHwnd(hwnd) }
    }
}

impl IRawElementProviderSimple2_Impl for Element_Impl {
    fn ShowContextMenu(&self) -> Result<()> {
        self.action(Action::ShowContextMenu, None)
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.read(|node, _, context| {
            let neighbor = match direction {
                uia::NavigateDirection_Parent => {
                    node.filtered_parent(&common_filter_with_root_exception)
                }
                uia::NavigateDirection_FirstChild => node.filtered_children(&common_filter).next(),
                uia::NavigateDirection_LastChild => {
                    node.filtered_children(&common_filter).next_back()
                }
                uia::NavigateDirection_NextSibling => {
                    node.following_filtered_siblings(&common_filter).next()
                }
                uia::NavigateDirection_PreviousSibling => {
                    node.preceding_filtered_siblings(&common_filter).next()
                }
                _ => None,
            };
            neighbor
                .map(|n| context.element(n.id()).into_interface())
                .ok_or_else(Error::empty)
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // A closed window event still needs its frozen runtime identity. This
        // is the only node-specific answer that survives removal from the tree.
        if self.is_root {
            return Ok(std::ptr::null_mut());
        }
        Ok(Array::integers(&[
            UiaAppendRuntimeId as i32,
            (self.serial >> 32) as i32,
            self.serial as i32,
        ])?
        .into_raw())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.read(|node, _, ctx| {
            let Some(rect) = node.bounding_box() else {
                return Ok(UiaRect::default());
            };
            let origin = ctx.origin()?;
            Ok(UiaRect {
                left: rect.x0 + origin.x,
                top: rect.y0 + origin.y,
                width: rect.width(),
                height: rect.height(),
            })
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.action(Action::Focus, None)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        Ok(context.element(context.root_id).into_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Element_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        self.read(|_, state, ctx| {
            let origin = ctx.origin()?;
            state
                .visibility
                .node_at_point(
                    state.tree.state(),
                    &state.viewports,
                    Point::new(x - origin.x, y - origin.y),
                )
                .map(|hit| ctx.element(hit).into_interface())
                .ok_or_else(Error::empty)
        })
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.read(|_, state, ctx| {
            state
                .tree
                .state()
                .focus_id()
                .filter(|id| *id != ctx.root_id)
                .map(|id| ctx.element(id).into_interface())
                .ok_or_else(Error::empty)
        })
    }
}
