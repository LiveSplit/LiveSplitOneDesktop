//! UIA document, selection and IME ranges for a single semantic element.
//! A retained pattern must recheck focus and privacy on every query. Chromium
//! returns the full mark from both IME queries and S_OK with null when inactive.
use super::{
    array::Array,
    context::{Context, unavailable},
    element::{Element, Element_Impl},
    range::RangeProvider,
};
use accesskit::{Action, Point, Rect, Role};
use accesskit_consumer::{FilterResult, NodeRef, TextPosition, TextRange};
use std::{
    ffi::c_void,
    ops::Range,
    ptr,
    sync::{Arc, Weak},
};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER, S_OK},
        System::Com::SAFEARRAY,
        UI::Accessibility::*,
    },
    core::{HRESULT, Interface, Ref, Result, interface},
};

/// ABI projection of ITextEditProvider. The SDK Rust return type cannot
/// express a successful null interface. Project just the two nullable out
/// parameters explicitly so even a caller with a nonzero slot sees null.
/// All inherited ITextProvider methods use the SDK projection.
///
/// # Safety
/// Implementations must preserve the SDK vtable order, validate both out
/// pointers and transfer exactly one owned reference on a non-null result.
#[interface("ea3605b4-3a05-400e-b5f9-4e91b40f6176")]
pub(crate) unsafe trait TextEdit: ITextProvider {
    fn get_active_composition(&self, range: *mut *mut c_void) -> HRESULT;
    fn get_conversion_target(&self, range: *mut *mut c_void) -> HRESULT;
}

impl Element_Impl {
    fn composition(&self) -> Result<Option<ITextRangeProvider>> {
        self.read(|node, state, context| {
            let Some(mark) = state.composition.as_ref().filter(|mark| {
                node.is_focused()
                    && !node.is_password_input()
                    && node.supports_text_ranges()
                    && mark.field == node.locate().0
            }) else {
                return Ok(None);
            };
            let Some(start) = node.text_position_from_global_utf16_index(mark.range.start) else {
                return Ok(None);
            };
            let Some(end) = node.text_position_from_global_utf16_index(mark.range.end) else {
                return Ok(None);
            };
            let mut range = start.to_degenerate_range();
            range.set_end(end);
            Ok(Some(RangeProvider::from_range(
                context,
                &self.generation,
                range,
            )))
        })
    }

    /// # Safety
    /// The caller supplies one writable COM interface out parameter or null.
    unsafe fn write_composition(&self, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return E_POINTER;
        }
        // SAFETY: The COM caller lends this writable slot for the call.
        unsafe { out.write(ptr::null_mut()) };
        match self.composition() {
            Ok(Some(range)) => {
                // SAFETY: Transfer one owned reference to the caller.
                unsafe { out.write(range.into_raw()) };
                S_OK
            }
            Ok(None) => S_OK,
            Err(e) => e.into(),
        }
    }
}

impl TextEdit_Impl for Element_Impl {
    unsafe fn get_active_composition(&self, out: *mut *mut c_void) -> HRESULT {
        // SAFETY: UIA supplies the interface's writable out parameter.
        unsafe { self.write_composition(out) }
    }

    unsafe fn get_conversion_target(&self, out: *mut *mut c_void) -> HRESULT {
        // SAFETY: UIA supplies the same out-parameter contract for both ranges.
        unsafe { self.write_composition(out) }
    }
}

/// A label owns its initial text, but a visual line or paragraph can also
/// contain sibling labels and links. As in Chromium, ranges for inline text
/// navigate in the enclosing document. A native edit control owns its own
/// document, selection and composition independently of surrounding content.
fn reading_document(node: NodeRef<'_>) -> Result<NodeRef<'_>> {
    if node.role() != Role::Label {
        return Ok(node);
    }
    // The builder wraps every window in a document. Without an enclosing
    // owner a label cannot safely follow line links into a sibling label.
    std::iter::successors(node.parent(), |n| n.parent())
        .find(|n| n.role() != Role::Label && n.supports_text_ranges())
        .ok_or_else(unavailable)
}

fn runs_in(node: NodeRef<'_>) -> impl DoubleEndedIterator<Item = NodeRef<'_>> {
    std::iter::once(node)
        .filter(|n| n.role() == Role::TextRun)
        .chain(node.filtered_children(|n| {
            if n.role() == Role::TextRun {
                FilterResult::Include
            } else {
                FilterResult::ExcludeNode
            }
        }))
}

pub(crate) fn has_text(node: NodeRef<'_>) -> bool {
    runs_in(node).next().is_some()
}

/// AccessKit exposes positions in a document by UTF-16 offset. Locate the
/// child's outermost runs once, so scanning preceding runs only compares IDs
/// and never walks their ancestry. Only provider queries pay this cost.
fn offsets(document: NodeRef<'_>, child: NodeRef<'_>) -> Result<Range<usize>> {
    let mut runs = runs_in(child);
    let first = runs.next().ok_or(E_INVALIDARG)?.id();
    let last = runs.next_back().map_or(first, |n| n.id());
    let mut offset = 0;
    let mut start = None;
    for run in runs_in(document) {
        if run.id() == first {
            start = Some(offset);
        }
        offset += run.raw_value().unwrap_or_default().encode_utf16().count();
        if run.id() == last {
            return Ok(start.ok_or_else(unavailable)?..offset);
        }
    }
    Err(unavailable())
}

/// RangeFromChild, TextChild and a label's own DocumentRange must agree on
/// both endpoints. Bias the exclusive end to the final run of the child so a
/// retained range remains usable if its following sibling is replaced.
fn extent<'a>(document: &'a NodeRef<'a>, child: NodeRef<'_>) -> Result<TextRange<'a>> {
    if !document.supports_text_ranges() {
        return Err(unavailable());
    }
    if document.id() == child.id() {
        return Ok(document.document_range());
    }
    let offsets = offsets(*document, child)?;
    let position = |offset| {
        document
            .text_position_from_global_utf16_index(offset)
            .ok_or_else(unavailable)
    };
    let mut range = position(offsets.start)?.to_degenerate_range();
    if !offsets.is_empty() {
        range.set_end(position(offsets.end)?.biased_to_end());
    }
    Ok(range)
}

/// Express a descendant's range in an ancestor's text stream, keeping an
/// exclusive end beside its last character at a link or paragraph boundary.
pub(crate) fn in_document<'a>(
    document: &'a NodeRef<'a>,
    range: TextRange<'a>,
) -> Result<TextRange<'a>> {
    if document.id() == range.node().id() {
        return Ok(range);
    }
    let base = offsets(*document, *range.node())?.start;
    let at = |position: TextPosition| {
        document
            .text_position_from_global_utf16_index(base + position.to_global_utf16_index())
            .ok_or_else(unavailable)
    };
    let mut result = at(range.start())?.to_degenerate_range();
    if !range.is_degenerate() {
        result.set_end(at(range.end())?.biased_to_end());
    }
    Ok(result)
}

/// Screen readers need nonzero area to place their cursor. Chromium gives
/// insertion points one physical pixel, even at high DPI. A structural break
/// belongs between two visual lines: expose the trailing and leading caret
/// positions so Narrator can outline the transition without falling back to
/// the entire window. Keep fully clipped runs out of the visible geometry.
pub(crate) fn visible_rectangles(range: &TextRange) -> Vec<Rect> {
    // A nonempty rectangle at an insertion point in physical screen coordinates.
    const CARET_WIDTH_PX: f64 = 1.0;
    let start = range.start();
    let empty = range.is_degenerate();
    if !empty
        && start.inner_node().data().is_line_breaking_object()
        && start.inner_node().id() == range.end().biased_to_end().inner_node().id()
    {
        let mut edges = Vec::new();
        for pos in [start.biased_to_end(), range.end().biased_to_start()] {
            if pos
                .inner_node()
                .data()
                .bounds()
                .is_some_and(|b| b.area() > 0.0)
            {
                for mut rect in pos.to_degenerate_range().bounding_boxes() {
                    if rect.height() > 0.0 {
                        rect.x1 = rect.x0 + CARET_WIDTH_PX;
                        edges.push(rect);
                    }
                }
            }
        }
        return edges;
    }
    let mut boxes = range.bounding_boxes();
    boxes.retain_mut(|b| {
        if empty && b.width() == 0.0 {
            b.x1 = b.x0 + CARET_WIDTH_PX;
        }
        b.height() > 0.0 && b.width() > 0.0
    });
    boxes
}

fn provider(ctx: &Arc<Context>, range: TextRange) -> ITextRangeProvider {
    let owner = ctx.element(range.node().id());
    RangeProvider::from_range(ctx, &owner.generation, range)
}

/// UIA asks an embedded element for the nearest text provider and the range
/// it occupies in that provider. A control without published text has no such
/// range in our document. Its element remains available to tree navigation.
pub(crate) fn text_container(node: NodeRef<'_>) -> Option<NodeRef<'_>> {
    let parent = node.parent()?;
    runs_in(node).next()?;
    std::iter::successors(Some(parent), |n| n.parent()).find(NodeRef::supports_text_ranges)
}

impl ITextChildProvider_Impl for Element_Impl {
    fn TextContainer(&self) -> Result<IRawElementProviderSimple> {
        self.read(|node, _, ctx| {
            let owner = text_container(node).ok_or_else(unavailable)?;
            Ok(ctx.element(owner.id()).into_interface())
        })
    }

    fn TextRange(&self) -> Result<ITextRangeProvider> {
        self.read(|node, _, ctx| {
            let parent = text_container(node).ok_or_else(unavailable)?;
            let document = reading_document(parent)?;
            Ok(provider(ctx, extent(&document, node)?))
        })
    }
}

impl ITextProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        self.read(|n, _, c| {
            // Selectable Markdown publishes its selection on the document,
            // including when the client asks through an inline static label.
            let document = reading_document(n)?;
            let selection = document.text_selection().map(|r| provider(c, r).into());
            Ok(Array::interfaces(selection.as_slice())?.into_raw())
        })
    }

    fn GetVisibleRanges(&self) -> Result<*mut SAFEARRAY> {
        self.read(|node, _, context| {
            if !node.supports_text_ranges() {
                return Err(unavailable());
            }
            let mut visible = Vec::new();
            let document = reading_document(node)?;
            let section = extent(&document, node)?;
            let mut start = section.start();
            // The first and last visual lines can extend outside an inline
            // provider. Its visible ranges contain only its own characters.
            while start < section.end() {
                let mut line = start.to_degenerate_range();
                let end = start.forward_to_line_end();
                line.set_end(if end > section.end() {
                    section.end()
                } else {
                    end
                });
                if !visible_rectangles(&line).is_empty() {
                    visible.push(provider(context, line).into());
                }
                let next = start.forward_to_line_start();
                if next <= start {
                    break;
                }
                start = next;
            }
            Ok(Array::interfaces(&visible)?.into_raw())
        })
    }

    fn RangeFromChild(&self, child: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        // A caller can pass any COM object. Query it before holding our tree.
        let child = child
            .ok()?
            .cast_object_ref::<Element>()
            .map_err(|_| E_INVALIDARG)?;
        if !Weak::ptr_eq(&self.context, &child.context) {
            return Err(E_INVALIDARG.into());
        }
        self.read(|owner, state, context| {
            if !owner.supports_text_ranges() || !context.current(child.id, &child.generation) {
                return Err(unavailable());
            }
            let child = state
                .tree
                .state()
                .node_by_id(child.id)
                .ok_or_else(unavailable)?;
            // Chromium's AXPlatformNodeTextProviderWin::RangeFromChild checks
            // the queried element first. Expanding a label range can reach a
            // sibling link, but the link belongs to its TextContainer's child
            // lookup; it never becomes a descendant of the original label.
            if !child.is_descendant_of(&owner) {
                return Err(E_INVALIDARG.into());
            }
            let document = reading_document(owner)?;
            Ok(provider(context, extent(&document, child)?))
        })
    }

    fn RangeFromPoint(&self, point: &UiaPoint) -> Result<ITextRangeProvider> {
        self.read(|n, _, c| {
            if !n.supports_text_ranges() {
                return Err(unavailable());
            }
            let origin = c.origin()?;
            let at = n.transform().inverse() * Point::new(point.x - origin.x, point.y - origin.y);
            let local = n.text_position_at_point(at);
            let document = reading_document(n)?;
            if document.id() == n.id() {
                return Ok(provider(c, local.to_degenerate_range()));
            }
            let start = offsets(document, n)?.start;
            let position = document
                .text_position_from_global_utf16_index(start + local.to_global_utf16_index())
                .ok_or_else(unavailable)?;
            Ok(provider(c, position.to_degenerate_range()))
        })
    }

    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        self.read(|n, _, c| {
            if !n.supports_text_ranges() {
                return Err(unavailable());
            }
            let document = reading_document(n)?;
            Ok(provider(c, extent(&document, n)?))
        })
    }

    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        self.read(|n, _, _| {
            Ok(
                if reading_document(n)?
                    .data()
                    .supports_action(Action::SetTextSelection)
                {
                    SupportedTextSelection_Single
                } else {
                    SupportedTextSelection_None
                },
            )
        })
    }
}
