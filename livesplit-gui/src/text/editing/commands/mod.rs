//! Editing intentions independent of keyboard layouts, native APIs or widgets.
//!
//! Platform keymaps and menu actions translate into this vocabulary. Controllers
//! execute against the focused field and retain clipboard, composition and focus
//! admission; movement geometry belongs to text layout rather than key policy.

mod kill_buffer;
pub use kill_buffer::KillBuffer;

// Viewport destinations are shared with scrolling geometry rather than owned
// by the editor's key policy. Preserve the existing public editing vocabulary.
pub use crate::interaction::scroll::Target as ScrollTarget;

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
    /// AppKit's paragraph stepping (`moveParagraphBackward:`): to the start
    /// of the paragraph, or of the previous one from its start.
    ParagraphBackward,
    /// AppKit's `moveParagraphForward:`: to the end of the paragraph, or of
    /// the next one from its end.
    ParagraphForward,
    /// Chromium's paragraph movement on Windows and Linux (Ctrl+Up): line by
    /// line, keeping the column, into the previous paragraph.
    ParagraphUp,
    /// Ctrl+Down: line by line, keeping the column, into the next paragraph.
    ParagraphDown,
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
