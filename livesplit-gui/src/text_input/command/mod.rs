//! Editing intentions independent of keyboard layouts, native APIs or widgets.
//!
//! Platform keymaps and menu actions translate into this vocabulary. Controllers
//! execute against the focused field and retain clipboard, composition and focus
//! admission; movement geometry belongs to text layout rather than key policy.

/// One editing action. A command contains no native key, event or owner handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditCommand {
    Move {
        movement: Movement,
        extend: bool,
    },
    Delete(Deletion),
    DeleteSelection,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    /// Insert a newline in multiline fields; advance single-line field focus.
    InsertNewline,
    /// Advance through the controller's fields, selecting the destination text.
    NextField {
        backwards: bool,
    },
    /// Clear active preedit first; otherwise release the controller's focus.
    Cancel,
}

/// Caret movement; line boundaries and vertical positions require retained layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Movement {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
}

/// Selection replacement or deletion relative to the current caret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Deletion {
    Backward,
    Forward,
    WordBackward,
    WordForward,
}
