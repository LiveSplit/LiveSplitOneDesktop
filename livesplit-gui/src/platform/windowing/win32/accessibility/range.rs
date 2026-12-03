//! UIA ranges retain weak text positions instead of keeping a widget alive.
//! All changes to a range resolve against one published tree. Foreign ranges
//! are identified through COM's checked downcast before reading Rust state.
use crate::{
    accessibility::document_breaks::OBJECT_REPLACEMENT,
    platform::{
        accessibility::Request,
        windowing::win32::accessibility::{
            array::Array,
            context::{Context, Snapshot, unavailable},
            text::{has_text, in_document, visible_rectangles},
            text_attributes,
        },
    },
};
use accesskit::{Action, ActionData, ActionRequest, Role, ScrollHint, TextSelection};
use accesskit_consumer::{
    FilterResult, FullNodeId, NodeRef, TextPosition, TextRange, TreeState, WeakTextRange,
    common_filter,
};
use std::{
    cmp::Ordering,
    ops::Range,
    sync::{Arc, Mutex, Weak},
};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, LPARAM},
        Globalization::{
            FIND_FROMEND, FIND_FROMSTART, FindNLSStringEx, LOCALE_NAME_INVARIANT, NORM_IGNORECASE,
        },
        System::{Com::SAFEARRAY, Variant::VARIANT},
        UI::Accessibility::{self as uia, *},
    },
    core::{BOOL, BSTR, Error, HRESULT, Interface, Ref, Result, implement},
};

/// A painted field may split the same text into new lines or bidi runs. Anchor
/// its ranges in the flat document, where reshaping cannot move an endpoint.
/// Structured document ranges retain their semantic run nodes across edits.
#[derive(Clone)]
enum SavedPosition {
    Editor {
        bookmark: WeakTextRange,
        offsets: Range<usize>,
    },
    Document(WeakTextRange),
}

impl SavedPosition {
    fn capture(range: TextRange) -> Self {
        if range.node().is_text_input() {
            Self::Editor {
                bookmark: range.downgrade(),
                offsets: range.start().to_global_utf16_index()..range.end().to_global_utf16_index(),
            }
        } else {
            Self::Document(range.downgrade())
        }
    }

    fn upgrade<'a>(&self, tree: &'a TreeState) -> Option<TextRange<'a>> {
        match self {
            Self::Document(range) => range.upgrade(tree),
            Self::Editor { bookmark, offsets } => {
                let node = bookmark.upgrade_node(tree)?;
                if !node.is_text_input() || node.is_password_input() || !node.supports_text_ranges()
                {
                    return None;
                }
                if let Some(range) = bookmark.upgrade(tree)
                    && range.start().to_global_utf16_index() == offsets.start
                    && range.end().to_global_utf16_index() == offsets.end
                {
                    return Some(range);
                }
                let position = |offset| {
                    node.text_position_from_global_utf16_index(offset)
                        .unwrap_or_else(|| node.document_end())
                };
                let mut range = position(offsets.start).to_degenerate_range();
                range.set_end(position(offsets.end));
                // The consumer ties positions created from a NodeRef to its
                // borrow. Resolve the new weak positions against the same
                // tree so the returned range lives for the snapshot read.
                range.downgrade().upgrade(tree)
            }
        }
    }
}

#[implement(ITextRangeProvider)]
pub(crate) struct RangeProvider {
    context: Weak<Context>,
    // A cross-document endpoint move can promote the saved range to the
    // window document. Its original provider must still be live on every call.
    owner: FullNodeId,
    generation: Arc<()>,
    position: Mutex<SavedPosition>,
}

impl RangeProvider {
    pub(crate) fn from_range(
        ctx: &Arc<Context>,
        generation: &Arc<()>,
        range: TextRange,
    ) -> ITextRangeProvider {
        Self::with_owner(ctx, range.node().id(), generation, range)
    }

    fn with_owner(
        ctx: &Arc<Context>,
        owner: FullNodeId,
        generation: &Arc<()>,
        range: TextRange,
    ) -> ITextRangeProvider {
        Self {
            context: Arc::downgrade(ctx),
            owner,
            generation: generation.clone(),
            position: Mutex::new(SavedPosition::capture(range)),
        }
        .into()
    }

    fn read<T>(
        &self,
        f: impl FnOnce(TextRange, &Arc<Context>, &Snapshot) -> Result<T>,
    ) -> Result<T> {
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        let state = context.state.read().expect("accessibility tree poisoned");
        let saved = self.position.lock().expect("accessibility range poisoned");
        if !context.current(self.owner, &self.generation) {
            return Err(unavailable());
        }
        let range = saved.upgrade(state.tree.state()).ok_or_else(unavailable)?;
        drop(saved);
        f(range, &context, &state)
    }

    fn with<T>(&self, f: impl FnOnce(&mut TextRange, &Arc<Context>) -> Result<T>) -> Result<T> {
        let ctx = self.context.upgrade().ok_or_else(unavailable)?;
        let state = ctx.state.read().expect("accessibility tree poisoned");
        let mut saved = self.position.lock().expect("accessibility range poisoned");
        if !ctx.current(self.owner, &self.generation) {
            return Err(unavailable());
        }
        let mut range = saved.upgrade(state.tree.state()).ok_or_else(unavailable)?;
        let result = f(&mut range, &ctx)?;
        *saved = SavedPosition::capture(range);
        Ok(result)
    }

    /// Narrator compares and copies endpoints between the window document and
    /// selectable Markdown. Their offsets start at different nodes, even when
    /// they point to the very same glyph. Only these mixed-document operations
    /// pay for translating offsets. Native editors keep independent ranges.
    fn pair<T>(
        &self,
        target: Ref<ITextRangeProvider>,
        inspect: impl for<'a> FnOnce(
            TextRange<'a>,
            TextRange<'a>,
            Option<NodeRef<'a>>,
            &mut SavedPosition,
        ) -> Result<T>,
    ) -> Result<T> {
        // QueryInterface can invoke foreign code. Resolve it before taking a
        // tree lock, and snapshot the other range before locking ours because
        // UIA clients also copy endpoints between two ends of the same range.
        let other = target
            .ok()?
            .cast_object_ref::<RangeProvider>()
            .map_err(|_| HRESULT(UIA_E_INVALIDOPERATION as i32))?;
        if !self.context.ptr_eq(&other.context) {
            return Err(E_INVALIDARG.into());
        }
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        let state = context.state.read().expect("accessibility tree poisoned");
        if !context.current(self.owner, &self.generation)
            || !context.current(other.owner, &other.generation)
        {
            return Err(unavailable());
        }
        let tree = state.tree.state();
        let other = other
            .position
            .lock()
            .expect("accessibility range poisoned")
            .upgrade(tree)
            .ok_or_else(unavailable)?;
        let mut saved = self.position.lock().expect("accessibility range poisoned");
        let ours = saved.upgrade(tree).ok_or_else(unavailable)?;
        if ours.node().id() == other.node().id() {
            return inspect(ours, other, None, &mut saved);
        }
        if ours.node().role() != Role::Document || other.node().role() != Role::Document {
            return Err(E_INVALIDARG.into());
        }
        let common = std::iter::successors(Some(*ours.node()), |n| n.parent())
            .find(|n| n.role() == Role::Document && other.node().is_descendant_of(n))
            .ok_or(E_INVALIDARG)?;
        inspect(ours, other, Some(common), &mut saved)
    }
}

/// AccessKit can keep an exclusive endpoint on the next run. Visit only the
/// text actually covered to choose the lowest common exposed UIA element.
fn covered_nodes<'a>(range: &TextRange<'a>) -> (NodeRef<'a>, NodeRef<'a>, NodeRef<'a>) {
    let mut first = None;
    let mut last = None;
    let mut boundary = None;
    range.traverse_text(|n, _| {
        if n.data().is_line_breaking_object() {
            boundary = Some(*n);
            return None;
        }
        first.get_or_insert(*n);
        last = Some(*n);
        None::<()>
    });
    let first = first.or(boundary).unwrap_or(*range.node());
    let last = last.unwrap_or(first);
    let common = std::iter::successors(Some(first), |n| n.parent())
        .find(|n| common_filter(n) == FilterResult::Include && last.is_descendant_of(n))
        .unwrap_or(*range.node());
    (first, last, common)
}

/// A structural newline has no widget path. Its rectangle is the trailing
/// edge of the preceding run. Scroll that run (or its embedded control) into
/// view when a paragraph ends at a row boundary.
fn scroll_target<'a>(document: &NodeRef<'a>, pos: TextPosition<'a>) -> NodeRef<'a> {
    if document.is_text_input() {
        return *document;
    }
    let mut run = *pos.inner_node();
    if run.data().is_line_breaking_object() {
        let filter = |n: &NodeRef| {
            if n.id() == document.id() || n.role() == Role::TextRun {
                FilterResult::Include
            } else {
                FilterResult::ExcludeNode
            }
        };
        if let Some(previous) = run.preceding_filtered_siblings(filter).next() {
            run = previous;
        }
    }
    // Editable runs are range endpoints without widget action paths. The
    // window document can reach them too, so route scrolling to the editor.
    if let Some(field) =
        std::iter::successors(run.parent(), |n| n.parent()).find(NodeRef::is_text_input)
    {
        return field;
    }
    if run.raw_value() == Some(OBJECT_REPLACEMENT)
        && let Some(parent) = run.parent().filter(|p| {
            matches!(
                p.role(),
                Role::Button
                    | Role::Link
                    | Role::ComboBox
                    | Role::ColorWell
                    | Role::Switch
                    | Role::Slider
            )
        })
    {
        return parent;
    }
    run
}

/// Compare run paths in the same tree, even when the text providers have
/// different roots. Only endpoint copies need a new AccessKit range. Comparing
/// ranges during scanning must not count every preceding character each time.
fn order(a: TextPosition, b: TextPosition, common: Option<NodeRef>) -> Result<Ordering> {
    let Some(common) = common else {
        return a.partial_cmp(&b).ok_or_else(|| E_INVALIDARG.into());
    };
    let key = |pos: TextPosition| {
        let run = pos.inner_node();
        let index = pos.to_raw().character_index;
        // The end of one run and the beginning of the next are the same
        // insertion point. Normalize within the common root, including when
        // this was the last run inside the nested document.
        if index == run.data().character_lengths().len()
            && let Some(next) = run
                .following_filtered_siblings(|n| {
                    if n.id() == common.id() || n.role() == Role::TextRun {
                        FilterResult::Include
                    } else {
                        FilterResult::ExcludeNode
                    }
                })
                .next()
        {
            return (next.relative_index_path(common.id()), 0);
        }
        (run.relative_index_path(common.id()), index)
    };
    Ok(key(a).cmp(&key(b)))
}

fn endpoint<'a>(range: &TextRange<'a>, e: TextPatternRangeEndpoint) -> Result<TextPosition<'a>> {
    match e {
        uia::TextPatternRangeEndpoint_Start => Ok(range.start()),
        uia::TextPatternRangeEndpoint_End => Ok(range.end()),
        _ => Err(E_INVALIDARG.into()),
    }
}

fn set<'a>(r: &mut TextRange<'a>, e: TextPatternRangeEndpoint, p: TextPosition<'a>) -> Result<()> {
    match e {
        uia::TextPatternRangeEndpoint_Start => r.set_start(p),
        uia::TextPatternRangeEndpoint_End => r.set_end(p),
        _ => return Err(E_INVALIDARG.into()),
    }
    Ok(())
}

fn step(p: TextPosition, unit: TextUnit, forward: bool, to_end: bool) -> Result<TextPosition> {
    Ok(match (unit, forward, to_end) {
        (uia::TextUnit_Character, true, false) => p.forward_to_character_start(),
        (uia::TextUnit_Character, true, true) => p.forward_to_character_end(),
        (uia::TextUnit_Character, false, _) => p.backward_to_character_start(),
        (uia::TextUnit_Word, true, false) => p.forward_to_word_start(),
        (uia::TextUnit_Word, true, true) => p.forward_to_word_end(),
        (uia::TextUnit_Word, false, _) => p.backward_to_word_start(),
        (uia::TextUnit_Line, true, false) => p.forward_to_line_start(),
        (uia::TextUnit_Line, true, true) => p.forward_to_line_end(),
        (uia::TextUnit_Line, false, _) => p.backward_to_line_start(),
        (uia::TextUnit_Paragraph, true, false) => p.forward_to_paragraph_start(),
        (uia::TextUnit_Paragraph, true, true) => p.forward_to_paragraph_end(),
        (uia::TextUnit_Paragraph, false, _) => p.backward_to_paragraph_start(),
        (uia::TextUnit_Format, true, false) => p.forward_to_format_start(),
        (uia::TextUnit_Format, true, true) => p.forward_to_format_end(),
        (uia::TextUnit_Format, false, _) => p.backward_to_format_start(),
        (uia::TextUnit_Page, true, false) => p.forward_to_page_start(),
        (uia::TextUnit_Page, true, true) => p.forward_to_page_end(),
        (uia::TextUnit_Page, false, _) => p.backward_to_page_start(),
        (uia::TextUnit_Document, true, _) => p.document_end(),
        (uia::TextUnit_Document, false, _) => p.document_start(),
        _ => return Err(E_INVALIDARG.into()),
    })
}

fn beginning(p: TextPosition, unit: TextUnit) -> Result<TextPosition> {
    let at = match unit {
        uia::TextUnit_Character => true,
        uia::TextUnit_Word => p.is_word_start(),
        uia::TextUnit_Format => p.is_format_start(),
        uia::TextUnit_Line => p.is_line_start(),
        uia::TextUnit_Paragraph => p.is_paragraph_start(),
        uia::TextUnit_Page => p.is_page_start(),
        uia::TextUnit_Document => p.is_document_start(),
        _ => return Err(E_INVALIDARG.into()),
    };
    if at {
        Ok(p)
    } else {
        step(p, unit, false, false)
    }
}

enum Destination {
    Start,
    End,
    WholeUnit,
}

fn advance(
    mut pos: TextPosition,
    unit: TextUnit,
    count: i32,
    destination: Destination,
) -> Result<(TextPosition, i32)> {
    let mut moved = 0;
    while moved != count {
        let forward = count > 0;
        if (forward && pos.is_document_end()) || (!forward && pos.is_document_start()) {
            break;
        }
        let next = step(pos, unit, forward, matches!(destination, Destination::End))?;
        // A caret can move after the last unit. A nonempty reading range has
        // to cover a unit at its destination. Counting the final edge as a move
        // would turn the last word into an invisible empty range.
        if (forward && matches!(destination, Destination::WholeUnit) && next.is_document_end())
            || next.partial_cmp(&pos) == Some(Ordering::Equal)
        {
            break;
        }
        pos = next;
        moved += count.signum();
    }
    Ok((pos, moved))
}

impl ITextRangeProvider_Impl for RangeProvider_Impl {
    fn Clone(&self) -> Result<ITextRangeProvider> {
        self.read(|r, c, _| {
            Ok(RangeProvider::with_owner(
                c,
                self.owner,
                &self.generation,
                r,
            ))
        })
    }

    fn Compare(&self, other: Ref<ITextRangeProvider>) -> Result<BOOL> {
        self.pair(other, |ours, theirs, common, _| {
            Ok(
                (order(ours.start(), theirs.start(), common)? == Ordering::Equal
                    && order(ours.end(), theirs.end(), common)? == Ordering::Equal)
                    .into(),
            )
        })
    }

    fn CompareEndpoints(
        &self,
        end: TextPatternRangeEndpoint,
        other: Ref<ITextRangeProvider>,
        other_end: TextPatternRangeEndpoint,
    ) -> Result<i32> {
        self.pair(other, |ours, theirs, common, _| {
            Ok(order(endpoint(&ours, end)?, endpoint(&theirs, other_end)?, common)? as i32)
        })
    }

    fn ExpandToEnclosingUnit(&self, u: TextUnit) -> Result<()> {
        self.with(|r, _| {
            let mut p = beginning(r.start(), u)?;
            // A caret after the final grapheme still has an enclosing character.
            // Chromium falls back to the preceding grapheme here so a reader can
            // describe the last character after reaching the document boundary.
            if u == uia::TextUnit_Character && p.is_document_end() {
                // Empty fields can contribute consecutive empty runs to the
                // window's stream. Find an actual predecessor before asking
                // the consumer to step over one grapheme.
                while p.to_raw().character_index == 0 {
                    if p.is_document_start() {
                        return Ok(());
                    }
                    p = p.biased_to_end();
                }
                p = p.backward_to_character_start();
            }
            r.set_start(p);
            if !p.is_document_end() {
                r.set_end(step(p, u, true, true)?);
            }
            Ok(())
        })
    }

    fn FindAttribute(
        &self,
        id: UIA_TEXTATTRIBUTE_ID,
        value: &VARIANT,
        backwards: BOOL,
    ) -> Result<ITextRangeProvider> {
        self.read(|r, c, _| {
            let span = text_attributes::find(&r, id, value, backwards.as_bool())
                .ok_or_else(Error::empty)?;
            let pos = |at| {
                r.node()
                    .text_position_from_global_utf16_index(at)
                    .ok_or_else(unavailable)
            };
            let mut found = pos(span.start)?.to_degenerate_range();
            found.set_end(pos(span.end)?);
            Ok(RangeProvider::with_owner(
                c,
                self.owner,
                &self.generation,
                found,
            ))
        })
    }

    fn FindText(&self, text: &BSTR, back: BOOL, ignore: BOOL) -> Result<ITextRangeProvider> {
        self.read(|r, c, _| {
            if text.is_empty() {
                return Err(E_INVALIDARG.into());
            }
            let document: Vec<u16> = r.text().encode_utf16().collect();
            // The NLS search returns the actual UTF-16 extent of its match.
            // Case folding can change length, so offsets into a lowercased
            // copy or the length of the query cannot locate the original text.
            let flags = if back.as_bool() {
                FIND_FROMEND
            } else {
                FIND_FROMSTART
            } | if ignore.as_bool() {
                NORM_IGNORECASE.0
            } else {
                0
            };
            let mut length = 0;
            if document.is_empty() {
                return Err(Error::empty());
            }
            i32::try_from(document.len()).map_err(|_| E_INVALIDARG)?;
            i32::try_from(text.len()).map_err(|_| E_INVALIDARG)?;
            // SAFETY: Both slices and the length out parameter live through
            // the call. The invariant locale is an SDK-owned terminated name.
            let index = unsafe {
                FindNLSStringEx(
                    LOCALE_NAME_INVARIANT,
                    flags,
                    &document,
                    text,
                    Some(&mut length),
                    None,
                    None,
                    LPARAM(0),
                )
            };
            let start = r.start().to_global_utf16_index()
                + usize::try_from(index).map_err(|_| Error::empty())?;
            let end = start + usize::try_from(length).map_err(|_| E_INVALIDARG)?;
            let node = r.node();
            // UIA ranges address accessible characters. A Unicode search
            // may match just part of one, for example inside a joined emoji.
            let endpoint = |index| {
                node.text_position_from_global_utf16_index(index)
                    .filter(|p| p.to_global_utf16_index() == index)
                    .ok_or_else(Error::empty)
            };
            let mut found = endpoint(start)?.to_degenerate_range();
            found.set_end(endpoint(end)?);
            Ok(RangeProvider::with_owner(
                c,
                self.owner,
                &self.generation,
                found,
            ))
        })
    }

    fn GetAttributeValue(&self, id: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        self.read(|r, _, _| text_attributes::value(&r, id))
    }

    fn GetBoundingRectangles(&self) -> Result<*mut SAFEARRAY> {
        self.read(|r, c, _| {
            let origin = c.origin()?;
            let coords = visible_rectangles(&r)
                .into_iter()
                .flat_map(|b| [b.x0 + origin.x, b.y0 + origin.y, b.width(), b.height()])
                .collect::<Vec<_>>();
            Ok(Array::coordinates(&coords)?.into_raw())
        })
    }

    fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
        self.read(|r, c, _| Ok(c.element(covered_nodes(&r).2.id()).into_interface()))
    }

    fn GetText(&self, max: i32) -> Result<BSTR> {
        if max < -1 {
            return Err(E_INVALIDARG.into());
        }
        self.read(|r, _, _| {
            let text = r.text();
            let mut len = 0;
            let end = text
                .char_indices()
                .find_map(|(i, ch)| {
                    len += ch.len_utf16();
                    (max >= 0 && len > max as usize).then_some(i)
                })
                .unwrap_or(text.len());
            Ok(BSTR::from(&text[..end]))
        })
    }

    fn Move(&self, unit: TextUnit, count: i32) -> Result<i32> {
        self.with(|r, _| {
            let collapsed = r.is_degenerate();
            let start = if collapsed {
                r.start()
            } else {
                beginning(r.start(), unit)?
            };
            let destination = if collapsed {
                Destination::Start
            } else {
                Destination::WholeUnit
            };
            let (start, moved) = advance(start, unit, count, destination)?;
            if moved != 0 {
                r.set_start(start);
                r.set_end(if collapsed {
                    start
                } else {
                    step(start, unit, true, true)?
                });
            }
            Ok(moved)
        })
    }

    fn MoveEndpointByUnit(
        &self,
        e: TextPatternRangeEndpoint,
        u: TextUnit,
        count: i32,
    ) -> Result<i32> {
        self.with(|r, _| {
            let (p, moved) = advance(
                endpoint(r, e)?,
                u,
                count,
                if e == uia::TextPatternRangeEndpoint_End {
                    Destination::End
                } else {
                    Destination::Start
                },
            )?;
            set(r, e, p)?;
            Ok(moved)
        })
    }

    fn MoveEndpointByRange(
        &self,
        e: TextPatternRangeEndpoint,
        other: Ref<ITextRangeProvider>,
        oe: TextPatternRangeEndpoint,
    ) -> Result<()> {
        self.pair(other, |ours, theirs, common, saved| {
            let (mut ours, theirs) = if let Some(ref common) = common {
                (in_document(common, ours)?, in_document(common, theirs)?)
            } else {
                (ours, theirs)
            };
            set(&mut ours, e, endpoint(&theirs, oe)?)?;
            *saved = SavedPosition::capture(ours);
            Ok(())
        })
    }

    fn Select(&self) -> Result<()> {
        let (sink, req) = self.read(|r, c, state| {
            // The window's reading range may enter selectable Markdown through
            // a heading or label outside it. Synchronize its real selection if
            // both endpoints belong to that document. A range spanning widgets
            // cannot be represented by one widget's selection.
            let mut start = r.start();
            let mut end = r.end();
            let (target_node, target_tree) =
                if r.node().data().supports_action(Action::SetTextSelection) {
                    r.node().locate()
                } else {
                    let selectable = |pos: TextPosition<'_>| {
                        std::iter::successors(Some(*pos.inner_node()), |n| n.parent())
                            .find(|n| n.data().supports_action(Action::SetTextSelection))
                            .filter(|n| n.role() == Role::Document)
                            .map(|n| n.locate())
                    };
                    // A shared insertion offset has an upstream and downstream
                    // representation. At the end of Markdown the downstream run
                    // can already be outside the widget that owns the caret.
                    start = start.biased_to_start();
                    end = if r.is_degenerate() {
                        start
                    } else {
                        end.biased_to_end()
                    };
                    if r.is_degenerate() && selectable(start).is_none() {
                        start = start.biased_to_end();
                        end = start;
                    }
                    selectable(start)
                        .filter(|id| Some(*id) == selectable(end))
                        .ok_or(HRESULT(UIA_E_INVALIDOPERATION as i32))?
                };
            // The TIP owns the marked selection until it finishes. Its displayed
            // offsets can address characters absent from the committed value.
            if state
                .composition
                .as_ref()
                .is_some_and(|mark| mark.field == target_node)
            {
                return Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into());
            }
            let selection = TextSelection {
                anchor: start.to_raw(),
                focus: end.to_raw(),
            };
            Ok((
                c.requests.clone(),
                ActionRequest {
                    action: Action::SetTextSelection,
                    target_node,
                    target_tree,
                    data: Some(ActionData::SetTextSelection(selection)),
                },
            ))
        })?;
        sink(Request::Action(req));
        Ok(())
    }

    fn AddToSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn ScrollIntoView(&self, top: BOOL) -> Result<()> {
        let (sink, req) = self.read(|r, c, _| {
            let (pos, hint) = if top.as_bool() {
                (r.start(), ScrollHint::TopEdge)
            } else {
                (r.end(), ScrollHint::BottomEdge)
            };
            // UIA ranges have an exclusive end. The next control can start
            // at the exact same offset as the end of the requested row.
            let pos = if !top.as_bool() && !r.is_degenerate() {
                pos.biased_to_end()
            } else {
                pos
            };
            let target = scroll_target(r.node(), pos);
            let (target_node, target_tree) = target.locate();
            Ok((
                c.requests.clone(),
                ActionRequest {
                    action: Action::ScrollIntoView,
                    target_node,
                    target_tree,
                    data: Some(ActionData::ScrollHint(hint)),
                },
            ))
        })?;
        sink(Request::Action(req));
        Ok(())
    }

    fn GetChildren(&self) -> Result<*mut SAFEARRAY> {
        self.read(|r, c, _| {
            let (first, last, common) = covered_nodes(&r);
            let mut children = Vec::new();
            let mut inside = false;
            for child in common.filtered_children(&common_filter) {
                inside |= first.is_descendant_of(&child);
                // Every child returned here must round-trip via RangeFromChild.
                // An embedded control has an object character in a form. An
                // element outside a selectable document's published text can
                // still appear in the fragment tree without occupying a range.
                if inside && has_text(child) {
                    children.push(c.element(child.id()).into_interface());
                }
                if last.is_descendant_of(&child) {
                    break;
                }
            }
            Ok(Array::interfaces(&children)?.into_raw())
        })
    }
}
