//! A native text editor keeps the editing state: the model holds only the
//! value and selection the editor commits.

use crate::{graphics::text::Affinity, text::editor::TextInput};
use std::ops::Range;

/// Holds nothing: composition, the caret column and undo history live in the
/// native editor.
pub(crate) struct Editing;

impl Editing {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn has_composition(&self) -> bool {
        false
    }

    pub(crate) fn end_composition(&mut self) {}

    pub(crate) fn forget_column(&mut self) {}

    pub(crate) fn break_coalescing(&mut self) {}

    pub(crate) fn invalidate_drag(&mut self) {}

    pub(crate) fn reset_history(&mut self) {}
}

impl TextInput {
    /// The native editor draws and moves its own caret, so the shared layout
    /// code sees the default side.
    pub(crate) fn caret_affinity(&self) -> Affinity {
        Affinity::Downstream
    }

    /// Replace `range` and place the caret after the replacement. The native
    /// editor keeps its own undo history, so nothing is recorded here.
    pub(crate) fn replace_range(&mut self, range: Range<usize>, replacement: &str) {
        self.bump_revision();
        self.text.replace_range(range.clone(), replacement);
        let caret = range.start + replacement.len();
        self.caret = caret;
        self.anchor = caret;
    }

    /// Replace the selection with `text`.
    pub fn insert_text(&mut self, text: &str) {
        self.replace_range(self.selection_range(), text);
    }

    /// The model never holds a composition: the native view shows its own.
    pub fn has_active_preedit(&self) -> bool {
        false
    }

    /// Without a composition the displayed text is the value itself.
    pub(crate) fn display_text(&self) -> String {
        self.text.clone()
    }

    pub(crate) fn composing_text(&self) -> Option<&str> {
        None
    }

    pub(crate) fn display_caret(&self) -> Option<usize> {
        Some(self.caret())
    }
}
