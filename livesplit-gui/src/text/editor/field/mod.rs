//! Text-field value, selection and field configuration.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.
//!
//! The model holds the value and selection every engine shares, and the
//! programmatic edits callers make (replacing the selection or the whole
//! value, inserting text). Interpreting the user's editing (keyboard edits,
//! caret navigation, input-method composition and undo history) belongs to
//! the editing engine, whose state and operations live in `editing`.

pub use crate::appearance::styles::{
    NumberSpacing, TextInputCaret, TextInputColors, TextInputContent, TextInputSingleLineAlign,
    TextInputStyle,
};
use crate::{
    graphics::{Rect, text::TextDirection},
    interaction::events::ImeHint,
    text::{
        boundaries::{clamp_to_char_boundary, utf16_to_utf8},
        editor::accessibility::DocumentOwner,
    },
};
use editing::Editing;
use std::{borrow::Cow, ops::Range};

mod editing;

/// One displayed circle per UTF-16 code unit keeps password layout and selection aligned.
pub(crate) const PASSWORD_MASK: &str = "●";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextInputSpinDirection {
    Increment,
    Decrement,
}

#[derive(Clone, Copy)]
pub struct TextInputSpinButtons {
    pub increment_enabled: bool,
    pub decrement_enabled: bool,
}

/// Background work a field reports at its trailing edge, such as
/// loading the suggestions themselves. Callers supply localized text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInputStatus<'a> {
    /// Work in progress, shown as a spinner. The description is its hover help
    /// and what assistive technology announces.
    Busy { description: &'a str },
    /// Work that failed, shown as a warning sign. The sign is a button after
    /// the text that retries the work: `retry` is its accessible name and the
    /// description its hover help.
    Failed {
        description: &'a str,
        retry: &'a str,
    },
}

#[derive(Clone)]
pub struct TextInputSuggestion {
    pub value: String,
    pub tooltip: Option<&'static str>,
}

/// A selection belongs to a logically focused control, even while its menu is
/// key. Only genuine window-hierarchy deactivation uses the inactive color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionAppearance {
    /// The control no longer owns logical focus; retained offsets are not shown.
    Hidden,
    /// The owner or one of its live owned popups has native focus.
    Active,
    /// The control retains logical focus while its window group is inactive.
    Inactive,
}

impl SelectionAppearance {
    /// Resolve logical ownership before window-group activity. Inactive styling
    /// must not resurrect the selection of a control that already lost focus.
    pub fn new(owned: bool, active: bool) -> Self {
        if !owned {
            Self::Hidden
        } else if active {
            Self::Active
        } else {
            Self::Inactive
        }
    }
}

/// Visual feedback for background work reported by a single-line field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextInputStatusMark {
    /// Work in progress: a spinner, turned this fraction of a revolution.
    Busy { turn: f32 },
    /// Work that failed: a warning sign.
    Failed,
}

/// A field can identify itself above the editable line or show a hint on
/// the empty line. A separate accessible name can identify either kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextInputCaption<'a> {
    #[default]
    None,
    /// A persistent label inside the field, including while editing.
    Label(&'a str),
    /// A hint displayed only while the field is empty.
    Placeholder(&'a str),
}

impl<'a> TextInputCaption<'a> {
    pub(crate) fn label(self) -> Option<&'a str> {
        match self {
            Self::Label(label) if !label.trim().is_empty() => Some(label),
            _ => None,
        }
    }

    pub(crate) fn placeholder(self) -> Option<&'a str> {
        match self {
            Self::Placeholder(hint) if !hint.is_empty() => Some(hint),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct TextInputProps<'a> {
    pub caption: TextInputCaption<'a>,
    pub inline_preview: Option<&'a str>,
    pub trailing_text: &'a str,
    pub spin_buttons: Option<TextInputSpinButtons>,
    pub suggestion_button: bool,
    /// Uses the caption's upper-right corner. On a field without a caption,
    /// the mark temporarily replaces the suggestion button.
    pub status: Option<TextInputStatusMark>,
    /// Space for caller-owned inline controls. Reserve this before shaping so
    /// scrolling, selection, and the IME caret cannot overlap the control.
    pub trailing_button_width: f32,
    pub outer_rect: Rect,
    /// Logical selection ownership and activity of this window's popup hierarchy.
    /// Native activation controls the border/caret separately through `focused`.
    pub selection: SelectionAppearance,
    pub focused: bool,
    pub caret_visible: bool,
}

pub struct TextInputField<T> {
    pub data: T,
    pub input: TextInput,
}

impl<T> TextInputField<T> {
    pub fn new(data: T, text: String, multiline: bool) -> Self {
        Self {
            data,
            input: TextInput::new(text, multiline),
        }
    }
}

pub struct TextInput {
    pub(crate) document_owner: DocumentOwner,
    text: String,
    secret: bool,
    secret_visible: bool,
    numeric_input: bool,
    caret: usize,
    anchor: usize,
    multiline: bool,
    horizontal_scroll: f32,
    direction: Option<TextDirection>,
    // Native selections can contain disjoint UTF-16 ranges. Most fields
    // retain only the primary anchor and caret and never allocate here.
    additional: Vec<Range<usize>>,
    revision: u64,
    // Counts deliberate history resets (`set_text_and_reset_history`), so a
    // native editor that keeps its own undo history can discard it as well.
    // Values the native editor committed itself never count.
    history_resets: u64,
    // What only the selected editing engine keeps (see `editing`).
    editing: Editing,
}

impl TextInput {
    pub fn new(text: String, multiline: bool) -> Self {
        let caret = text.len();
        Self {
            document_owner: DocumentOwner::default(),
            text,
            secret: false,
            secret_visible: false,
            numeric_input: false,
            caret,
            anchor: caret,
            multiline,
            horizontal_scroll: 0.0,
            direction: None,
            additional: Vec::new(),
            revision: 0,
            history_resets: 0,
            editing: Editing::new(),
        }
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// Mask presentation without replacing the editable value, so paste,
    /// selection and undo continue to operate on the original credential.
    pub fn set_secret(&mut self, secret: bool) {
        if self.secret != secret {
            self.bump_revision();
            self.secret_visible = false;
        }

        self.secret = secret;
    }

    /// Override this field's base writing direction, including neutral text
    /// and the meaning of its horizontal editing commands. None restores the
    /// field default: independent paragraph directions in a multiline field.
    /// Masked passwords always present a left-to-right row.
    pub fn set_writing_direction(&mut self, direction: Option<TextDirection>) {
        if self.direction != direction {
            self.direction = direction;
            self.bump_revision();
        }
    }

    pub(crate) fn writing_direction(&self) -> Option<TextDirection> {
        if self.is_secret_masked() {
            Some(TextDirection::LTR)
        } else {
            self.direction
        }
    }

    pub(crate) fn additional_ranges(&self) -> &[Range<usize>] {
        &self.additional
    }

    pub(crate) fn set_additional_ranges(&mut self, ranges: &[Range<usize>]) {
        if self.additional != ranges {
            ranges.clone_into(&mut self.additional);
            self.bump_revision();
        }
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    pub fn is_secret_visible(&self) -> bool {
        self.secret_visible
    }

    /// Visibility is presentation state, never an edit or part of undo history.
    /// Retain the secret classification while revealed so completion and other
    /// credential-specific behavior cannot accidentally treat it as plain text.
    pub fn set_secret_visible(&mut self, visible: bool) {
        let next = self.secret && visible;

        if next != self.secret_visible {
            self.bump_revision();
            self.secret_visible = next;
        }
    }

    pub(crate) fn is_secret_masked(&self) -> bool {
        self.secret && !self.secret_visible
    }

    /// Request a numeric keyboard for a field whose grammar accepts numbers.
    /// The caller knows the grammar. Durations and hex colors can share a
    /// number's visual alignment while still needing punctuation or letters.
    pub fn set_numeric_input(&mut self, numeric: bool) {
        if self.numeric_input != numeric {
            self.numeric_input = numeric;
            self.bump_revision();
        }
    }

    pub(crate) fn ime_hint(&self) -> ImeHint {
        // Revealing changes presentation only. The platform decides how to
        // protect sensitive input, including whether its IME may compose.
        if self.is_secret() {
            ImeHint::SENSITIVE_DATA
        } else if self.numeric_input {
            ImeHint::NUMBER
        } else {
            ImeHint::NONE
        }
    }

    pub(crate) fn set_accessibility_selection(&mut self, anchor: usize, caret: usize) {
        // Assistive selection addresses the published mask's characters, not
        // bytes of the credential. The mask contains one circle per UTF-16 unit,
        // just like the shaped paragraph. Never use its offsets as UTF-8 bytes.
        let (anchor, caret) = if self.is_secret_masked() {
            (
                utf16_to_utf8(&self.text, anchor),
                utf16_to_utf8(&self.text, caret),
            )
        } else {
            (anchor, caret)
        };

        self.set_selection(anchor, caret);
    }

    pub(crate) fn presentation_text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.is_secret_masked() {
            // A solid circle stays legible at normal control font sizes; the
            // typographic bullet is noticeably smaller in our UI fonts.
            // Paragraphs index their text in UTF-16. One circle per UTF-16 unit
            // preserves all existing caret, selection, hit-test and IME index
            // conversions, including when a pasted value contains Unicode.
            Cow::Owned(PASSWORD_MASK.repeat(text.encode_utf16().count()))
        } else {
            Cow::Borrowed(text)
        }
    }

    /// The active endpoint in the committed UTF-8 text, including during composition.
    pub(crate) fn caret(&self) -> usize {
        self.caret
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.caret
    }

    pub fn selected_text(&self) -> Option<String> {
        let selection = self.selection_range();

        if selection.is_empty() {
            return None;
        }

        Some(self.text[selection].to_owned())
    }

    fn forget_selection_geometry(&mut self) {
        self.additional.clear();
        self.editing.forget_column();
    }

    pub fn set_selection(&mut self, anchor: usize, caret: usize) {
        let anchor = clamp_to_char_boundary(&self.text, anchor);
        let caret = clamp_to_char_boundary(&self.text, caret);

        if self.anchor != anchor
            || self.caret != caret
            || self.editing.has_composition()
            || !self.additional.is_empty()
        {
            self.bump_revision();
        }

        self.editing.break_coalescing();
        self.anchor = anchor;
        self.caret = caret;
        self.editing.end_composition();
        self.forget_selection_geometry();
    }

    pub fn set_caret(&mut self, index: usize, extend: bool) {
        let index = clamp_to_char_boundary(&self.text, index);

        // Pointer motion within the same glyph must not invalidate the shaped
        // paragraph on every event. Clearing composition still changes geometry.
        if self.caret != index
            || !self.additional.is_empty()
            || (!extend && (self.anchor != index || self.editing.has_composition()))
        {
            self.bump_revision();
        }

        self.editing.break_coalescing();
        self.caret = index;

        if !extend {
            self.anchor = index;
            self.editing.end_composition();
        }

        self.forget_selection_geometry();
    }

    pub fn replace_selection(&mut self, replacement: &str) {
        self.replace_range(self.selection_range(), replacement);
    }

    /// Replace the whole value as one distinct undoable edit, placing the caret
    /// at its end and clearing composition. Undo restores the previous value,
    /// caret and selection; no intermediate Select All enters the history.
    pub fn replace_text(&mut self, replacement: &str) {
        // Even an identical value must end typing coalescing: accepting a
        // completion still makes the next keystroke a distinct undo step.
        self.editing.break_coalescing();
        self.replace_range(0..self.text.len(), replacement);
    }

    pub fn select_all(&mut self) {
        if self.anchor != 0 || self.caret != self.text.len() || self.editing.has_composition() {
            self.bump_revision();
        }

        self.editing.break_coalescing();
        self.anchor = 0;
        self.caret = self.text.len();
        self.editing.end_composition();
        self.forget_selection_geometry();
    }

    pub fn clear_selection(&mut self) {
        if self.anchor != self.caret {
            self.bump_revision();
        }

        self.editing.break_coalescing();
        self.anchor = self.caret;
        self.forget_selection_geometry();
    }

    pub fn set_text_and_reset_history(&mut self, text: String) {
        self.replace_whole_text(text);
        self.editing.reset_history();
        self.history_resets = self.history_resets.wrapping_add(1);
    }

    pub(crate) fn refresh_text(&mut self, text: &str, focused: bool) {
        if self.text == text {
            return;
        }

        let (anchor, caret) = (self.anchor, self.caret);
        let whole_value = self.selection_range() == (0..self.text.len());
        self.set_text_and_reset_history(text.to_owned());

        if focused {
            // Tab selects the whole destination, even when it was empty.
            // Keep a partial selection or explicit caret at its byte offsets,
            // clamped by set_selection to valid boundaries in the new value.
            if whole_value && anchor <= caret {
                self.select_all();
            } else if whole_value {
                self.set_selection(text.len(), 0);
            } else {
                self.set_selection(anchor, caret);
            }
        }
    }

    /// Take a value a native text editor committed. The editor keeps its own
    /// undo history for it, so the field's history and reset count stay.
    pub(crate) fn set_committed_text(&mut self, text: String) {
        self.replace_whole_text(text);
    }

    pub(crate) fn history_resets(&self) -> u64 {
        self.history_resets
    }

    fn replace_whole_text(&mut self, text: String) {
        self.bump_revision();
        self.editing.invalidate_drag();
        self.text = text;
        let caret = self.text.len();
        self.caret = caret;
        self.anchor = caret;
        self.editing.end_composition();
        self.forget_selection_geometry();
        self.horizontal_scroll = 0.0;
    }

    pub(crate) fn selection_range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub(crate) fn horizontal_scroll(&self) -> f32 {
        self.horizontal_scroll
    }

    pub(crate) fn set_horizontal_scroll(&mut self, horizontal_scroll: f32) {
        // Painting scrolls a single-line field to follow the composition caret.
        // TSF uses the document revision to detect edits from outside its lock.
        // Advancing it here would revoke the active mark on the next keystroke.
        // The painted paragraph origin already reports the move to range clients.
        self.horizontal_scroll = horizontal_scroll;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Versions the field value, selection, composition and input settings used
    /// by native editors. Paint-only changes such as horizontal scrolling are
    /// tracked by the painted layout. A revision is local to this field.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    fn bump_revision(&mut self) {
        // Revisions are only compared with the last one a caller observed.
        // Wrapping would take 2^64 changes between two observations.
        self.revision = self.revision.wrapping_add(1);
    }
}

pub fn normalize_paste_text(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.lines().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::TextInput;

    #[test]
    fn horizontal_scrolling_preserves_the_document_revision() {
        let mut input = TextInput::new("text".into(), false);
        let revision = input.revision();
        for offset in [8.0, 0.0] {
            input.set_horizontal_scroll(offset);
            assert_eq!(input.horizontal_scroll(), offset);
            assert_eq!(input.revision(), revision);
        }
    }
}
