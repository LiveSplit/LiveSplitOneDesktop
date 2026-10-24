//! Editing intentions independent of keyboard layouts, native APIs or widgets.
//!
//! Platform keymaps and menu actions translate into this vocabulary. Controllers
//! execute against the focused field and retain clipboard, composition and focus
//! admission; movement geometry belongs to text layout rather than key policy.

mod kill_buffer;
pub use kill_buffer::KillBuffer;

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
    /// Delete to a boundary, retaining non-secret text in the kill buffer.
    Kill(Boundary),
    Yank,
    Transpose,
    /// A viewport action; text controllers leave it to their enclosing scroller.
    Scroll(ScrollTarget),
    /// Insert a newline only in multiline fields, without advancing field focus.
    InsertLineBreak,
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
    /// Move through shaped text by the visible text viewport's height.
    PageUp,
    PageDown,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
    ParagraphStart,
    ParagraphEnd,
    ParagraphBackward,
    ParagraphForward,
    /// Vertical movement in multiline inputs, start/end movement in one line.
    UpOrStart,
    DownOrEnd,
}

/// Selection replacement or deletion relative to the current caret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Deletion {
    Backward,
    Forward,
    WordBackward,
    WordForward,
}

/// Extent for a kill operation; line ends use shaped geometry, paragraphs use LF.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Boundary {
    LineStart,
    LineEnd,
    ParagraphStart,
    ParagraphEnd,
}

/// Scroll-only intentions never reposition a text field's caret or selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScrollTarget {
    DocumentStart,
    DocumentEnd,
    PageUp,
    PageDown,
}
