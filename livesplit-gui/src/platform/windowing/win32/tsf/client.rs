//! Adapts one live retained field to a TSF edit transaction. The focus token
//! and revision guard edits made while Windows calls back into the application.
//! All borrows end before invoking a sink or releasing any COM interface.

use crate::{
    graphics::Rect,
    text::{
        boundaries::{utf8_to_utf16, utf16_to_utf8},
        editor::{
            RangeLayout, TextInput, TextInputLayout,
            composition::Cursor,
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

    /// Apply the buffer a lock grant ended with. `started` is the committed
    /// UTF-16 range a composition began over, given only by the grant that
    /// started it. `composing` is the composition's current extent in
    /// `buffer`, or None once no composition is active, and `runs` are its
    /// display attributes. `owner_confirming` is set while the application
    /// itself terminates the composition.
    fn finish(
        &self,
        buffer: Buffer,
        started: Option<Range<i32>>,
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
    origin: Origin,
    text: Rc<Vec<u16>>,
    revision: u64,
    selection: TS_SELECTION_ACP,
}

/// What a marked composition stands in for: the committed field range its
/// preedit replaces, and the field's selection from before the composition.
///
/// That selection is not the final one. Ending the composition restores it
/// only as the starting point for Undo, before the service's own final
/// selection is applied. Detaching restores it as the field's selection, but
/// only while focus is live and the application has not changed the field
/// since the mark was made.
#[derive(Clone)]
struct Origin {
    range: Range<usize>,
    anchor: usize,
    caret: usize,
}

impl Origin {
    /// The origin of a composition that begins over the committed UTF-16
    /// range `started`, keeping the field's current selection.
    fn starting(input: &TextInput, started: Range<i32>) -> Result<Self> {
        if started.start < 0
            || started.end < started.start
            || started.end as usize > input.text().encode_utf16().count()
        {
            return Err(TS_E_INVALIDPOS.into());
        }
        let range = utf16_to_utf8(input.text(), started.start as usize)
            ..utf16_to_utf8(input.text(), started.end as usize);
        Ok(Self {
            range,
            anchor: input.anchor(),
            caret: input.caret(),
        })
    }
}

impl Field {
    fn detach(&self) {
        let Some(mark) = self.marked.take() else {
            return;
        };
        if self.focus.is_live() {
            self.model.with_input(|input, _| {
                if input.revision() == mark.revision {
                    input.set_selection(mark.origin.anchor, mark.origin.caret);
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

    /// Show the service's composition `span` of `buffer` as the field's
    /// styled preedit.
    fn mark(
        &self,
        input: &mut TextInput,
        buffer: Buffer,
        started: Option<Range<i32>>,
        span: Range<i32>,
        runs: Rc<[Run]>,
    ) -> Result<()> {
        if !buffer.edited
            && !buffer.selected
            && started.is_none()
            && self
                .marked
                .borrow()
                .as_ref()
                .is_some_and(|m| m.span == span && m.runs == runs)
        {
            return Ok(());
        }
        let candidate = buffer.editable_range(span.start, span.end)?;
        let text =
            String::from_utf16(&buffer.text[candidate.clone()]).map_err(|_| TS_E_INVALIDPOS)?;
        let mut marked = self.marked.borrow_mut();
        let origin = match marked.as_ref() {
            Some(mark) => mark.origin.clone(),
            None => Origin::starting(input, started.ok_or(TF_E_DISCONNECTED)?)?,
        };
        let origin = commit_outside_mark(input, &buffer, &candidate, origin)?;
        input.set_selection(origin.range.start, origin.range.end);
        let interim = buffer
            .selection
            .style
            .fInterimChar
            .as_bool()
            .then_some(buffer.selection.acpStart..buffer.selection.acpEnd);
        let clauses = attributes::project(&runs, span.clone(), &text, interim);
        // Clause attributes can change independently of the selection.
        // Like Chromium's RenderWidgetHostViewAura::SetCompositionText,
        // paint the field caret at the selection end. Korean IMEs may
        // select an interim syllable while displaying the caret after
        // it. Keep the actual selection for TSF's next read below.
        let at = buffer.selection.acpEnd.clamp(span.start, span.end) - span.start;
        let cursor = Cursor::Caret(utf16_to_utf8(&text, at as usize));
        input.set_styled_preedit(text, cursor, clauses);
        *marked = Some(Marked {
            runs,
            span,
            origin,
            text: buffer.text,
            revision: input.revision(),
            selection: buffer.selection,
        });
        Ok(())
    }

    /// End the marked composition, if there is one, and apply the service's
    /// final text and selection. A grant that edits without a composition
    /// takes this path too.
    fn unmark(&self, input: &mut TextInput, buffer: Buffer, owner_confirming: bool) -> Result<()> {
        let prior = self.marked.take();
        if let Some(mark) = prior.as_ref() {
            // Restore the pre-composition selection as the starting point
            // for Undo. The service supplies the final value and selection.
            input.set_selection(mark.origin.anchor, mark.origin.caret);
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
    }
}

/// Commit what the service changed outside the new mark, `candidate` in
/// `buffer`, and return the origin the mark keeps.
fn commit_outside_mark(
    input: &mut TextInput,
    buffer: &Buffer,
    candidate: &Range<usize>,
    origin: Origin,
) -> Result<Origin> {
    // A service may confirm the beginning of a conversion while
    // keeping its suffix marked, or correct another word in this
    // grant. Commit the text outside the new mark as one edit.
    // Escape then restores only the still-provisional range.
    if input.text()[..origin.range.start]
        .encode_utf16()
        .eq(buffer.text[..candidate.start].iter().copied())
        && input.text()[origin.range.end..]
            .encode_utf16()
            .eq(buffer.text[candidate.end..].iter().copied())
    {
        return Ok(origin);
    }
    let mut committed =
        String::from_utf16(&buffer.text[..candidate.start]).map_err(|_| TS_E_INVALIDPOS)?;
    let at = committed.len();
    committed
        .push_str(&String::from_utf16(&buffer.text[candidate.end..]).map_err(|_| TS_E_INVALIDPOS)?);
    input.set_selection(origin.anchor, origin.caret);
    if input.text() != committed {
        input.replace_text(&committed);
    }
    Ok(Origin {
        range: at..at,
        anchor: at,
        caret: at,
    })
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
        started: Option<Range<i32>>,
        composing: Option<Range<i32>>,
        runs: Rc<[Run]>,
        owner_confirming: bool,
    ) -> Result<()> {
        self.access(|input, _| {
            if input.revision() != buffer.revision {
                return Err(TF_E_DISCONNECTED.into());
            }
            match composing {
                Some(span) => self.mark(input, buffer, started, span, runs),
                None => self.unmark(input, buffer, owner_confirming),
            }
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
                layout.map(|(layout, viewport)| layout.range_layout(input, viewport)),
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
