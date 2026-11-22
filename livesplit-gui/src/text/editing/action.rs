//! Standard editing actions shared by menus and focused fields. Their command mapping is independent of clipboard and window ownership.

use crate::text::editing::commands::EditCommand;

/// Standard Edit-menu actions. Keyboard navigation uses the wider EditCommand
/// vocabulary; menu descriptions never need to expose caret/layout operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
}

impl Action {
    /// Complete supported vocabulary; menu grouping/order remains caller-owned.
    pub const ALL: [Self; 7] = [
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::Delete,
        Self::SelectAll,
    ];

    /// Translate once at the editing boundary, sharing keyboard execution.
    pub fn command(self) -> EditCommand {
        match self {
            Self::Undo => EditCommand::Undo,
            Self::Redo => EditCommand::Redo,
            Self::Cut => EditCommand::Cut,
            Self::Copy => EditCommand::Copy,
            Self::Paste => EditCommand::Paste,
            Self::Delete => EditCommand::DeleteSelection,
            Self::SelectAll => EditCommand::SelectAll,
        }
    }
}
