//! Adapts one live retained field to a TSF edit transaction. The focus token
//! and revision guard edits made while Windows calls back into the application.
//! All borrows end before invoking a sink or releasing any COM interface.

use crate::{
    graphics::Rect,
    text::{
        boundaries::{utf8_to_utf16, utf16_to_utf8},
        editor::{
            RangeLayout, TextInput, TextInputLayout,
            editing::{Token, retained::Model},
        },
    },
    tsf::attributes::{self, Run},
};
use std::{cell::RefCell, ops::Range, rc::Rc};
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        UI::TextServices::{
            InputScope, TF_E_DISCONNECTED, TS_AE_END, TS_AE_START, TS_E_INVALIDPOS, TS_E_NOLAYOUT,
            TS_SELECTION_ACP, TS_SELECTIONSTYLE,
        },
    },
    core::Result,
};

pub(crate) struct Buffer {
    pub(crate) text: Rc<Vec<u16>>,
    pub(crate) selection: TS_SELECTION_ACP,
    pub(crate) revision: u64,
    pub(crate) private: bool,
    pub(crate) edited: bool,
    pub(crate) selected: bool,
}

impl Buffer {
    pub(crate) fn range(&self, start: i32, end: i32) -> Result<Range<usize>> {
        if start < 0 || end < start || end as usize > self.text.len() {
            return Err(TS_E_INVALIDPOS.into());
        }
        Ok(start as usize..end as usize)
    }

    pub(crate) fn editable_range(&self, start: i32, end: i32) -> Result<Range<usize>> {
        let range = self.range(start, end)?;
        // TSF reads code units. An edit that bisects a surrogate cannot be
        // projected into Rust's UTF-8 field without changing its neighbors.
        for offset in [range.start, range.end] {
            if self
                .text
                .get(offset)
                .is_some_and(|c| (0xdc00..=0xdfff).contains(c))
            {
                return Err(TS_E_INVALIDPOS.into());
            }
        }
        Ok(range)
    }
}

pub(crate) trait Client {
    fn insert_character(&self, character: char) -> Result<bool>;
    fn disconnect(&self);
    fn scope(&self) -> Result<InputScope>;
    fn revision(&self) -> Result<u64>;
    fn snapshot(&self) -> Result<Buffer>;
    fn finish(
        &self,
        buffer: Buffer,
        start: Option<Range<i32>>,
        composing: Option<Range<i32>>,
        runs: Rc<[Run]>,
        owner_confirming: bool,
    ) -> Result<()>;
    fn extent(&self, range: Range<usize>, revision: u64) -> Result<(Rect, bool)>;
    fn control_bounds(&self) -> Result<Option<Rect>>;
    fn layout(&self) -> Result<(u64, Option<RangeLayout>)>;
}

/// Bind the native document to exactly the focus interval the widget lent.
pub(crate) fn bind(model: Rc<dyn Model>, focus: Token) -> Result<Rc<dyn Client>> {
    if !model.token().is_some_and(|own| own.matches(&focus)) {
        return Err(TF_E_DISCONNECTED.into());
    }
    Ok(Rc::new(Field {
        model,
        focus,
        marked: RefCell::default(),
    }))
}

struct Field {
    model: Rc<dyn Model>,
    focus: Token,
    marked: RefCell<Option<Marked>>,
}

struct Marked {
    runs: Rc<[Run]>,
    span: Range<i32>,
    original: Range<usize>,
    text: Rc<Vec<u16>>,
    anchor: usize,
    caret: usize,
    revision: u64,
    selection: TS_SELECTION_ACP,
}

impl Field {
    fn detach(&self) {
        let Some(mark) = self.marked.take() else {
            return;
        };
        if self.focus.is_live() {
            self.model.with_input(|input, _| {
                if input.revision() == mark.revision {
                    input.set_selection(mark.anchor, mark.caret);
                } else {
                    // The application changed the field while it was marked.
                    // Preserve its new selection and discard this service's
                    // provisional display before lending it to a new document.
                    input.clear_preedit();
                }
            });
        }
    }

    fn access<R>(
        &self,
        edit: impl FnOnce(&mut TextInput, Option<(&TextInputLayout, Option<Rect>)>) -> Result<R>,
    ) -> Result<R> {
        if !self.focus.is_live() {
            return Err(TF_E_DISCONNECTED.into());
        }
        self.model
            .with_input(|input, layout| {
                let owned = self.marked.borrow();
                if let Some(mark) = owned.as_ref()
                    && mark.revision != input.revision()
                {
                    return Err(TF_E_DISCONNECTED.into());
                }
                if input.has_active_preedit() && owned.is_none() {
                    return Err(E_ACCESSDENIED.into());
                }
                drop(owned);
                edit(input, layout)
            })
            .ok_or(TF_E_DISCONNECTED)?
    }
}

impl Drop for Field {
    fn drop(&mut self) {
        self.detach()
    }
}

impl Client for Field {
    fn disconnect(&self) {
        self.detach();
    }

    fn insert_character(&self, character: char) -> Result<bool> {
        self.access(|input, _| {
            if self.marked.borrow().is_some() {
                return Err(E_ACCESSDENIED.into());
            }
            let character = match character {
                '\r' | '\n' if input.is_multiline() => '\n',
                ch if ch.is_control() => return Ok(false),
                ch => ch,
            };
            input.insert_text(character.encode_utf8(&mut [0; 4]));
            Ok(true)
        })
    }

    fn scope(&self) -> Result<InputScope> {
        self.access(|input, _| Ok(crate::tsf::scope::for_hint(input.ime_hint())))
    }

    fn revision(&self) -> Result<u64> {
        self.access(|input, _| Ok(input.revision()))
    }

    fn snapshot(&self) -> Result<Buffer> {
        self.access(|input, _| {
            if input.is_secret() {
                // A service may query the privacy attribute, but never seed a
                // document with the credential, even if the user revealed it.
                return Ok(Buffer {
                    text: Rc::default(),
                    revision: input.revision(),
                    selection: TS_SELECTION_ACP::default(),
                    private: true,
                    edited: false,
                    selected: false,
                });
            }
            if let Some(mark) = self.marked.borrow().as_ref() {
                let text = mark.text.clone();
                return Ok(Buffer {
                    text,
                    revision: input.revision(),
                    selection: mark.selection,
                    private: false,
                    edited: false,
                    selected: false,
                });
            }
            let text: Vec<_> = input.text().encode_utf16().collect();
            i32::try_from(text.len()).map_err(|_| TS_E_INVALIDPOS)?;
            let bytes = input.selection_range();
            let start = utf8_to_utf16(input.text(), bytes.start) as i32;
            let end = utf8_to_utf16(input.text(), bytes.end) as i32;
            let reversed = input.anchor() != bytes.start;
            Ok(Buffer {
                text: Rc::new(text),
                private: false,
                revision: input.revision(),
                edited: false,
                selected: false,
                selection: TS_SELECTION_ACP {
                    acpStart: start,
                    acpEnd: end,
                    style: TS_SELECTIONSTYLE {
                        ase: if reversed { TS_AE_START } else { TS_AE_END },
                        fInterimChar: false.into(),
                    },
                },
            })
        })
    }

    fn finish(
        &self,
        buffer: Buffer,
        start: Option<Range<i32>>,
        composing: Option<Range<i32>>,
        runs: Rc<[Run]>,
        owner_confirming: bool,
    ) -> Result<()> {
        self.access(|input, _| {
            if input.revision() != buffer.revision {
                return Err(TF_E_DISCONNECTED.into());
            }
            if let Some(span) = composing {
                if !buffer.edited
                    && !buffer.selected
                    && start.is_none()
                    && self
                        .marked
                        .borrow()
                        .as_ref()
                        .is_some_and(|m| m.span == span && m.runs == runs)
                {
                    return Ok(());
                }
                let candidate = buffer.editable_range(span.start, span.end)?;
                let text = String::from_utf16(&buffer.text[candidate.clone()])
                    .map_err(|_| TS_E_INVALIDPOS)?;
                let mut marked = self.marked.borrow_mut();
                let (mut original, mut anchor, mut caret) = if let Some(mark) = marked.as_ref() {
                    (mark.original.clone(), mark.anchor, mark.caret)
                } else {
                    let start = start.ok_or(TF_E_DISCONNECTED)?;
                    if start.start < 0
                        || start.end < start.start
                        || start.end as usize > input.text().encode_utf16().count()
                    {
                        return Err(TS_E_INVALIDPOS.into());
                    }
                    let original = utf16_to_utf8(input.text(), start.start as usize)
                        ..utf16_to_utf8(input.text(), start.end as usize);
                    let selection = input.selection_range();
                    let caret = if input.anchor() == selection.start {
                        selection.end
                    } else {
                        selection.start
                    };
                    (original, input.anchor(), caret)
                };
                // A service may confirm the beginning of a conversion while
                // keeping its suffix marked, or correct another word in this
                // grant. Commit the text outside the new mark as one edit.
                // Escape then restores only the still-provisional range.
                if !input.text()[..original.start]
                    .encode_utf16()
                    .eq(buffer.text[..candidate.start].iter().copied())
                    || !input.text()[original.end..]
                        .encode_utf16()
                        .eq(buffer.text[candidate.end..].iter().copied())
                {
                    let mut committed = String::from_utf16(&buffer.text[..candidate.start])
                        .map_err(|_| TS_E_INVALIDPOS)?;
                    let at = committed.len();
                    committed.push_str(
                        &String::from_utf16(&buffer.text[candidate.end..])
                            .map_err(|_| TS_E_INVALIDPOS)?,
                    );
                    input.set_selection(anchor, caret);
                    if input.text() != committed {
                        input.replace_text(&committed);
                    }
                    original = at..at;
                    anchor = at;
                    caret = at;
                }
                input.set_selection(original.start, original.end);
                let local = |offset: i32| {
                    utf16_to_utf8(
                        &text,
                        (offset.clamp(span.start, span.end) - span.start) as usize,
                    )
                };
                let interim = buffer
                    .selection
                    .style
                    .fInterimChar
                    .as_bool()
                    .then_some(buffer.selection.acpStart..buffer.selection.acpEnd);
                let clauses = attributes::project(&runs, span.clone(), &text, interim);
                let cursor = clauses
                    .iter()
                    .find(|c| c.style.target)
                    .map(|c| (c.range.start, c.range.end))
                    .unwrap_or_else(|| {
                        (
                            local(buffer.selection.acpStart),
                            local(buffer.selection.acpEnd),
                        )
                    });
                input.set_styled_preedit(text, Some(cursor), clauses);
                *marked = Some(Marked {
                    runs,
                    span,
                    original,
                    anchor,
                    caret,
                    text: buffer.text,
                    revision: input.revision(),
                    selection: buffer.selection,
                });
                return Ok(());
            }

            let prior = self.marked.take();
            if let Some(mark) = prior.as_ref() {
                // Restore the pre-composition selection as the starting point
                // for Undo. The service supplies the final value and selection.
                input.set_selection(mark.anchor, mark.caret);
            }

            // Microsoft Japanese IME can start both typing over a selection
            // and F6 reconversion by marking the same range before replacing
            // it. On Escape it erases the typed replacement, but writes the
            // original characters back when abandoning reconversion. Applying
            // its final buffer preserves both outcomes, as in Chromium.
            // https://github.com/chromium/chromium/blob/bd978cc8489e498e709a40f55b1037e521b5a22d/ui/base/ime/win/tsf_text_store.cc#L753-L794
            if buffer.edited || prior.is_some() {
                let text = String::from_utf16(&buffer.text).map_err(|_| TS_E_INVALIDPOS)?;
                // All SetText calls from one service transaction enter the
                // editor as one undoable change, preserving its old selection.
                if input.text() != text {
                    input.replace_text(&text);
                }
            }
            // EndComposition can arrive in a grant of its own. The service's
            // last selection still belongs to the committed text, including
            // when the edit was in the middle of a longer field.
            if buffer.selected || buffer.edited || prior.is_some() {
                let selection = buffer.selection;
                let start = utf16_to_utf8(input.text(), selection.acpStart as usize);
                let end = utf16_to_utf8(input.text(), selection.acpEnd as usize);
                if let Some(mark) = &prior
                    && owner_confirming
                    && !buffer.selected
                {
                    // Host confirmation leaves the caret after the converted
                    // text. The inherited selection can still cover a clause
                    // or Korean syllable. Typing would otherwise replace it.
                    let caret = if buffer.edited {
                        end
                    } else {
                        utf16_to_utf8(input.text(), mark.span.end as usize)
                    };
                    input.set_selection(caret, caret);
                } else if prior.is_some() && selection.style.fInterimChar.as_bool() {
                    // An interim selection belongs only to the composition,
                    // even if the processor itself ends it in this grant.
                    input.set_selection(end, end);
                } else if selection.style.ase == TS_AE_START {
                    input.set_selection(end, start);
                } else {
                    input.set_selection(start, end);
                }
            }
            Ok(())
        })
    }

    fn extent(&self, range: Range<usize>, revision: u64) -> Result<(Rect, bool)> {
        self.access(|input, layout| {
            if input.is_secret() {
                return Err(E_ACCESSDENIED.into());
            }
            if input.revision() != revision {
                return Err(TS_E_NOLAYOUT.into());
            }
            let (layout, clip) = layout.ok_or(TS_E_NOLAYOUT)?;
            Ok(layout.range_bounds(input, range, clip))
        })
    }

    fn layout(&self) -> Result<(u64, Option<RangeLayout>)> {
        self.access(|input, layout| {
            Ok((
                input.revision(),
                layout.map(|(layout, viewport)| layout.range_layout(viewport)),
            ))
        })
    }

    fn control_bounds(&self) -> Result<Option<Rect>> {
        self.access(|_, layout| {
            Ok(layout.map(|(layout, viewport)| {
                let mut field = layout.text_bounds();
                if let Some(viewport) = viewport
                    && !field.intersect(viewport)
                {
                    return Rect::new_empty();
                }
                field
            }))
        })
    }
}
