//! Shared Windows/Linux command, context-menu and dialog shortcut policy.
//!
//! This module owns no input events or widget state. Callers supply modifier state;
//! other modifiers do not change whether the primary command modifier is active.

use crate::{
    platform::input::{DialogKeyAction, editing},
    text_input::EditCommand,
};
use winit::keyboard::{Key, ModifiersState, NamedKey};

/// The ordinary page extent for callers explicitly requesting caret movement.
/// Existing Windows/Linux keymaps do not translate keys into this command.
pub(crate) fn caret_page_distance(viewport_height: f32) -> f32 {
    viewport_height.max(0.0)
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
