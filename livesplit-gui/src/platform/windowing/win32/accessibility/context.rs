//! Shared read-only view for automation threads. Only the runner replaces the
//! tree. Element generation lasts until removal, and COM handles weakly reference
//! this window. Never notify UIA or dispatch an action with a tree lock held.
use crate::{
    accessibility::{Composition, NativeSemantics, geometry::Viewports},
    platform::{
        accessibility::RequestSink,
        windowing::win32::accessibility::{
            element::Element,
            events::{Changes, focused_caret},
            visibility::Visibility,
        },
    },
};
use accesskit::{Point, TreeUpdate};
use accesskit_consumer::{FullNodeId, Tree};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        UI::Accessibility::{IRawElementProviderSimple, UIA_E_ELEMENTNOTAVAILABLE},
    },
    core::{ComObject, Error, HRESULT, Result},
};

pub(crate) fn unavailable() -> Error {
    HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into()
}

pub(crate) struct Snapshot {
    placeholder: bool,
    deferred_caret: Option<FullNodeId>,
    pub(crate) tree: Tree,
    pub(crate) composition: Option<Composition>,
    pub(crate) viewports: Viewports,
    pub(crate) visibility: Visibility,
}

pub(crate) struct Context {
    // An HWND is an opaque identifier. UIA can call from MTA workers. Those
    // calls read the published snapshot and never dereference the window.
    hwnd: isize,
    pub(crate) root_id: FullNodeId,
    serial: AtomicU64,
    pub(crate) requests: RequestSink,
    pub(crate) state: RwLock<Snapshot>,
    // Always acquire the tree lock before the generation cache when both are needed.
    elements: Mutex<HashMap<FullNodeId, ComObject<Element>>>,
}

impl Context {
    pub(crate) fn new(
        hwnd: HWND,
        requests: RequestSink,
        tree: TreeUpdate,
        focused: bool,
        placeholder: bool,
    ) -> Arc<Self> {
        let tree = Tree::new(tree, focused);
        let viewports = Viewports::default();
        let mut visibility = Visibility::default();
        visibility.refresh(tree.state(), &viewports, |_, _| {});
        Arc::new(Self {
            hwnd: hwnd.0 as isize,
            root_id: tree.state().root_id(),
            serial: AtomicU64::new(1),
            requests,
            state: RwLock::new(Snapshot {
                tree,
                placeholder,
                deferred_caret: None,
                composition: None,
                viewports,
                visibility,
            }),
            elements: Mutex::default(),
        })
    }

    pub(crate) fn hwnd(&self) -> HWND {
        HWND(self.hwnd as _)
    }

    pub(crate) fn origin(&self) -> Result<Point> {
        let mut point = POINT::default();
        // SAFETY: ClientToScreen writes one live POINT and validates the HWND.
        unsafe { ClientToScreen(self.hwnd(), &mut point) }.ok()?;
        Ok(Point::new(point.x as f64, point.y as f64))
    }

    pub(crate) fn element(self: &Arc<Self>, id: FullNodeId) -> ComObject<Element> {
        self.elements
            .lock()
            .expect("provider cache poisoned")
            .entry(id)
            .or_insert_with(|| {
                ComObject::new(Element::new(
                    Arc::downgrade(self),
                    id,
                    self.serial.fetch_add(1, Ordering::Relaxed),
                    id == self.root_id,
                ))
            })
            .clone()
    }

    pub(crate) fn current(&self, id: FullNodeId, generation: &Arc<()>) -> bool {
        self.elements
            .lock()
            .expect("provider cache poisoned")
            .get(&id)
            .is_some_and(|e| Arc::ptr_eq(&e.generation, generation))
    }

    pub(crate) fn remove(&self, id: FullNodeId) {
        self.elements
            .lock()
            .expect("provider cache poisoned")
            .remove(&id);
    }

    pub(crate) fn current_provider(
        self: &Arc<Self>,
        id: FullNodeId,
    ) -> Option<IRawElementProviderSimple> {
        // A notification can reenter the runner and remove later recipients.
        // Never recreate an element from an ID absent from this publication.
        let state = self.state.read().expect("accessibility tree poisoned");
        state.tree.state().node_by_id(id)?;
        Some(self.element(id).into_interface())
    }

    pub(crate) fn root(self: &Arc<Self>) -> IRawElementProviderSimple {
        self.element(self.root_id).into_interface()
    }

    #[cfg(test)]
    pub(crate) fn update(
        self: &Arc<Self>,
        tree: TreeUpdate,
        composition: Option<Composition>,
        listening: bool,
    ) -> Changes<'_> {
        self.apply(
            tree,
            NativeSemantics {
                composition,
                ..Default::default()
            },
            listening,
        )
    }

    pub(crate) fn apply(
        self: &Arc<Self>,
        tree: TreeUpdate,
        native: NativeSemantics,
        listening: bool,
    ) -> Changes<'_> {
        let state = &mut *self.state.write().expect("accessibility tree poisoned");
        let previous = std::mem::replace(&mut state.composition, native.composition);
        let mut changes = Changes::new(self, listening);
        if std::mem::take(&mut state.placeholder) {
            // The one-node placeholder only satisfied WM_GETOBJECT synchronously.
            // Existing live regions and selected rows did not just appear. Seed
            // them silently, announcing only the previously unknown real focus.
            state.tree = Tree::new(tree, state.tree.state().is_host_focused());
            state.viewports = native.viewports;
            state
                .visibility
                .refresh(state.tree.state(), &state.viewports, |_, _| {});
            if listening && let Some(focus) = state.tree.state().focus_id() {
                changes.focus(focus);
            }
            return changes;
        }
        let previous_caret = listening
            .then(|| focused_caret(state.tree.state()))
            .flatten();
        state.tree.update_and_process_changes(tree, &mut changes);
        // A clip or transform can move without changing any descendant node.
        // Only geometry changes require a walk. Reuse the visibility cache and
        // report transitions on surviving elements after releasing this lock.
        if changes.geometry_changed || state.viewports != native.viewports {
            state.viewports = native.viewports;
            let tree = state.tree.state();
            state
                .visibility
                .refresh(tree, &state.viewports, |id, value| {
                    changes.offscreen(tree, id, value)
                });
        }
        let deferred = state.deferred_caret.take();
        if listening {
            state.deferred_caret = changes.caret_bounds_changed(
                previous_caret,
                state.tree.state(),
                deferred,
                state.composition.is_some(),
            );
        }
        if listening
            && state.tree.state().is_host_focused()
            && previous != state.composition
            && let Some(mark) = &state.composition
            && let Some(field) = state
                .tree
                .state()
                .focus()
                .filter(|n| n.locate().0 == mark.field)
        {
            changes.marked(field.id(), &mark.text);
        }
        changes
    }

    pub(crate) fn set_minimized(self: &Arc<Self>, minimized: bool, listening: bool) -> Changes<'_> {
        let mut changes = Changes::new(self, listening);
        let state = &mut *self.state.write().expect("accessibility tree poisoned");
        let tree = state.tree.state();
        state
            .visibility
            .set_minimized(minimized, |id, value| changes.offscreen(tree, id, value));
        changes
    }

    pub(crate) fn set_focus(self: &Arc<Self>, focused: bool) {
        let listening = Changes::listening();
        let mut state = self.state.write().expect("accessibility tree poisoned");
        let mut changes = Changes::new(self, listening);
        if !focused {
            state.deferred_caret = None;
        }
        state
            .tree
            .update_host_focus_state_and_process_changes(focused, &mut changes);
        drop(state);
        changes.raise();
    }
}
