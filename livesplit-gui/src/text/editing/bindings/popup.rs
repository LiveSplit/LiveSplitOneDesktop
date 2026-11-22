//! Interpret editing commands for a suggestion list while its field keeps native focus.

use crate::{
    interaction::bindings::popup::{KeyAction, Kind},
    text::editor::{EditCommand, Movement},
};

/// AppKit may translate a remapped key before its raw companion arrives. Lists
/// interpret navigation while leaving field editing with its native owner.
pub(crate) fn edit_action(kind: Kind, command: EditCommand, repeat: bool) -> KeyAction {
    if kind != Kind::Suggestions {
        return KeyAction::None;
    }

    match command {
        EditCommand::Move {
            movement: Movement::Down | Movement::DownOrEnd,
            extend: false,
        } => KeyAction::Next,
        EditCommand::Move {
            movement: Movement::Up | Movement::UpOrStart,
            extend: false,
        } => KeyAction::Previous,
        EditCommand::InsertNewline => KeyAction::Accept,
        EditCommand::NextField { .. } => KeyAction::AcceptAndEdit,
        EditCommand::Cancel => KeyAction::Cancel,
        _ => KeyAction::Edit,
    }
    .for_repeat(repeat)
}

/// Consume a semantic downward movement only for an editable combo's opener.
/// Native backends keep their ordinary Down versus DownOrEnd translation.
pub(crate) fn opens_suggestions(command: EditCommand) -> bool {
    matches!(
        command,
        EditCommand::Move {
            movement: Movement::Down | Movement::DownOrEnd,
            extend: false,
        }
    )
}
