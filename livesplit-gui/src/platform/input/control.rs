//! Shared Windows/Linux command, context-menu and dialog shortcut policy.
//!
//! This module owns no input events or widget state. Callers supply modifier state;
//! other modifiers do not change whether the primary command modifier is active.

use crate::{
    interaction::events::{ElementState, Key, KeyEvent, ModifiersState, NamedKey},
    platform::input::{self, DialogKeyAction, editing},
    text::editor::{EditCommand, Movement, ScrollTarget},
};

/// Read-only documents share the fields' bindings, except that plain Page keys
/// scroll the document rather than move a caret; with Shift they extend the
/// selection by a page, as in a field. Chromium likewise moves a caret by page
/// only in editable content.
pub(crate) fn document_command_for_key(
    event: &KeyEvent,
    modifiers: ModifiersState,
) -> Option<EditCommand> {
    if event.state == ElementState::Pressed {
        match event.logical_key.as_ref() {
            Key::Named(NamedKey::Home | NamedKey::End) if modifiers.control_key() => {
                return Some(EditCommand::Move {
                    movement: if event.logical_key == Key::Named(NamedKey::Home) {
                        Movement::DocumentStart
                    } else {
                        Movement::DocumentEnd
                    },
                    extend: modifiers.shift_key(),
                });
            }
            Key::Named(NamedKey::PageUp | NamedKey::PageDown) => {
                let backwards = event.logical_key == Key::Named(NamedKey::PageUp);
                return Some(if modifiers.shift_key() {
                    EditCommand::Move {
                        movement: if backwards {
                            Movement::PageUp
                        } else {
                            Movement::PageDown
                        },
                        extend: true,
                    }
                } else {
                    EditCommand::Scroll(if backwards {
                        ScrollTarget::PageUp
                    } else {
                        ScrollTarget::PageDown
                    })
                });
            }
            _ => {}
        }
    }

    input::command_for_key(event, modifiers)
}

/// The share of the visible height a page moves, so that some of the last
/// page stays visible: Chromium's `kMinFractionToStepWhenPaging`
/// (`cc/input/scroll_utils.h`), which Windows and Linux use without the
/// fixed overlap limit macOS adds.
const PAGE_STEP_FRACTION: f32 = 0.875;

/// The distance caret movement by page covers (PageUp/PageDown in a field,
/// Shift+Page in a document), as Chromium's `ScrollUtils::CalculatePageStep`
/// computes it for `MoveCommands::VerticalScrollDistance`.
pub(crate) fn caret_page_distance(viewport_height: f32) -> f32 {
    viewport_height.max(0.0) * PAGE_STEP_FRACTION
}

/// Preserve Return-to-focused-footer and existing modifier handling in dialogs.
/// Modifier filtering here would change established Windows/Linux behavior.
pub fn dialog_key_action(
    key: Key<&str>,
    _modifiers: ModifiersState,
    footer_has_focus: bool,
) -> DialogKeyAction {
    match key {
        Key::Named(NamedKey::Enter) if !footer_has_focus => DialogKeyAction::Default,
        Key::Named(NamedKey::Escape) => DialogKeyAction::Cancel,
        _ => DialogKeyAction::Widget,
    }
}

/// Report Control, independently of Meta, Shift and Alt.
pub fn command_modifier_active(modifiers: ModifiersState) -> bool {
    modifiers.control_key()
}

pub(crate) fn edit_shortcut(key: Key<&str>, modifiers: ModifiersState) -> Option<EditCommand> {
    editing::shortcut(key, modifiers, command_modifier_active(modifiers))
}

pub(crate) fn context_menu_shortcut(key: Key<&str>, modifiers: ModifiersState) -> bool {
    // Windows and GNOME both specify Menu and Shift+F10 for the focused item:
    // https://support.microsoft.com/en-au/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec
    // https://help.gnome.org/gnome-help/keyboard-nav.html
    // Require exact modifiers so unrelated application shortcuts remain usable.
    match key {
        Key::Named(NamedKey::ContextMenu) => modifiers.is_empty(),
        Key::Named(NamedKey::F10) => modifiers == ModifiersState::SHIFT,
        _ => false,
    }
}
