//! Existing shared keyboard policy, separate from editing execution.
//!
//! The backend supplies its primary shortcut modifier and its deletion
//! bindings ([`Policy`]). Movement, Backspace and Delete match their modifiers
//! exactly, as in Chromium's key table (`EditingBehavior`'s
//! `kKeyboardCodeKeyDownEntries` on Windows and Linux): Control moves by word
//! on Left/Right, by paragraph on Up/Down and to the document's ends on
//! Home/End, Page keys move the caret by a page, and Shift extends each of
//! them. A combination without a binding, such as Alt or the Windows key with
//! an arrow, or AltGr with Backspace, does nothing instead of falling back to
//! a looser binding, and the controller does not type its text either. Focus,
//! preedit, clipboard and redraw admission remain with the controller.

use crate::{
    interaction::events::{Key, ModifiersState, NamedKey},
    text::editor::{Boundary, Deletion, EditCommand, Movement},
};

/// The deletion bindings that differ between Windows and Linux.
#[derive(Clone, Copy)]
pub(crate) struct Policy {
    /// Alt+Backspace undoes and Alt+Shift+Backspace redoes, which Windows edit
    /// controls inherited from DOS-era editors.
    pub alt_backspace_undoes: bool,
    /// Ctrl+Shift+Backspace deletes to the start of the visual line into the
    /// kill buffer, as in GTK and Chromium on Linux.
    pub ctrl_shift_backspace_kills_line: bool,
}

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

pub(crate) fn named(
    key: NamedKey,
    modifiers: ModifiersState,
    policy: Policy,
) -> Option<EditCommand> {
    // Movement and deletion compare every modifier; Shift is part of some
    // bindings, so it is matched rather than ignored. AltGr counts as a
    // modifier without a binding, as Control+Alt does in Chromium on Windows,
    // where Windows reports AltGr that way.
    let exact = (
        modifiers.control_key(),
        modifiers.shift_key(),
        modifiers.alt_key(),
        modifiers.meta_key() || modifiers.alt_graph_key(),
    );

    match key {
        NamedKey::ArrowLeft
        | NamedKey::ArrowRight
        | NamedKey::ArrowUp
        | NamedKey::ArrowDown
        | NamedKey::Home
        | NamedKey::End
        | NamedKey::PageUp
        | NamedKey::PageDown => {
            // Only Control and Shift take part in movement bindings; with
            // Control, Page keys have none either.
            let (control, extend, false, false) = exact else {
                return None;
            };

            movement(key, control).map(|movement| EditCommand::Move { movement, extend })
        }
        NamedKey::Insert => match exact {
            (true, false, false, false) => Some(EditCommand::Copy),
            (false, true, false, false) => Some(EditCommand::Paste),
            _ => None,
        },
        NamedKey::Backspace => match exact {
            // Shift+Backspace is ordinary Backspace, so a held Shift
            // while correcting a capital does not stop deletion.
            (false, _, false, false) => Some(EditCommand::Delete(Deletion::Backward)),
            (true, false, false, false) => Some(EditCommand::Delete(Deletion::WordBackward)),
            (true, true, false, false) if policy.ctrl_shift_backspace_kills_line => {
                Some(EditCommand::Kill(Boundary::LineStart))
            }
            (false, false, true, false) if policy.alt_backspace_undoes => Some(EditCommand::Undo),
            (false, true, true, false) if policy.alt_backspace_undoes => Some(EditCommand::Redo),
            _ => None,
        },
        NamedKey::Delete => match exact {
            (false, false, false, false) => Some(EditCommand::Delete(Deletion::Forward)),
            (true, false, false, false) => Some(EditCommand::Delete(Deletion::WordForward)),
            // Shift+Delete cuts, like Ctrl+X, in every Windows and Linux
            // toolkit; it takes the clipboard path, so a failed clipboard
            // write keeps the selection.
            (false, true, false, false) => Some(EditCommand::Cut),
            _ => None,
        },
        NamedKey::Enter => Some(EditCommand::InsertNewline),
        NamedKey::Tab => Some(EditCommand::NextField {
            backwards: modifiers.shift_key(),
        }),
        NamedKey::Escape => Some(EditCommand::Cancel),
        _ => None,
    }
}

/// The movement a navigation key makes, with Control held or not.
fn movement(key: NamedKey, control: bool) -> Option<Movement> {
    Some(match (key, control) {
        (NamedKey::ArrowLeft, false) => Movement::Left,
        (NamedKey::ArrowLeft, true) => Movement::WordLeft,
        (NamedKey::ArrowRight, false) => Movement::Right,
        (NamedKey::ArrowRight, true) => Movement::WordRight,
        (NamedKey::ArrowUp, false) => Movement::Up,
        (NamedKey::ArrowUp, true) => Movement::ParagraphUp,
        (NamedKey::ArrowDown, false) => Movement::Down,
        (NamedKey::ArrowDown, true) => Movement::ParagraphDown,
        (NamedKey::Home, false) => Movement::LineStart,
        (NamedKey::Home, true) => Movement::DocumentStart,
        (NamedKey::End, false) => Movement::LineEnd,
        (NamedKey::End, true) => Movement::DocumentEnd,
        (NamedKey::PageUp, false) => Movement::PageUp,
        (NamedKey::PageDown, false) => Movement::PageDown,
        _ => return None,
    })
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;
    use crate::text::editing::bindings::{linux, windows};

    #[test]
    fn insert_clipboard_shortcuts_require_the_exact_modifiers() {
        for policy in [windows::EDITING_POLICY, linux::EDITING_POLICY] {
            for (modifiers, expected) in [
                (ModifiersState::CONTROL, Some(EditCommand::Copy)),
                (ModifiersState::SHIFT, Some(EditCommand::Paste)),
                (ModifiersState::CONTROL | ModifiersState::SHIFT, None),
                (ModifiersState::empty(), None),
            ] {
                assert_eq!(named(NamedKey::Insert, modifiers, policy), expected);
            }
        }
    }
}
