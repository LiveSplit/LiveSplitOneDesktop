//! Existing shared keyboard policy, separate from editing execution.
//!
//! The backend supplies its primary shortcut modifier. Named movement/deletion
//! retains Control word navigation and Shift extension, including extra modifiers;
//! focus, preedit, clipboard and redraw admission remain with the controller.

use crate::text_input::{Deletion, EditCommand, Movement};
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub(crate) fn shortcut(
    key: Key<&str>,
    modifiers: ModifiersState,
    command_active: bool,
) -> Option<EditCommand> {
    if !command_active {
        return None;
    }

    let Key::Character(text) = key else {
        return None;
    };

    Some(if text.eq_ignore_ascii_case("a") {
        EditCommand::SelectAll
    } else if text.eq_ignore_ascii_case("z") {
        if modifiers.shift_key() {
            EditCommand::Redo
        } else {
            EditCommand::Undo
        }
    } else if text.eq_ignore_ascii_case("y") {
        EditCommand::Redo
    } else if text.eq_ignore_ascii_case("c") {
        EditCommand::Copy
    } else if text.eq_ignore_ascii_case("x") {
        EditCommand::Cut
    } else if text.eq_ignore_ascii_case("v") {
        EditCommand::Paste
    } else {
        return None;
    })
}

pub(crate) fn named(key: NamedKey, modifiers: ModifiersState) -> Option<EditCommand> {
    let by_word = modifiers.control_key();

    let movement = match key {
        NamedKey::ArrowLeft => {
            if by_word {
                Movement::WordLeft
            } else {
                Movement::Left
            }
        }
        NamedKey::ArrowRight => {
            if by_word {
                Movement::WordRight
            } else {
                Movement::Right
            }
        }
        NamedKey::ArrowUp => Movement::Up,
        NamedKey::ArrowDown => Movement::Down,
        NamedKey::Home => Movement::LineStart,
        NamedKey::End => Movement::LineEnd,
        NamedKey::Backspace => {
            return Some(EditCommand::Delete(if by_word {
                Deletion::WordBackward
            } else {
                Deletion::Backward
            }));
        }
        NamedKey::Delete => {
            return Some(EditCommand::Delete(if by_word {
                Deletion::WordForward
            } else {
                Deletion::Forward
            }));
        }
        NamedKey::Enter => return Some(EditCommand::InsertNewline),
        NamedKey::Tab => {
            return Some(EditCommand::NextField {
                backwards: modifiers.shift_key(),
            });
        }
        NamedKey::Escape => return Some(EditCommand::Cancel),
        _ => return None,
    };

    Some(EditCommand::Move {
        movement,
        extend: modifiers.shift_key(),
    })
}
