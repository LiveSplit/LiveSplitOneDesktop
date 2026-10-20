//! Shared Windows/Linux command and context-menu shortcut policy.
//!
//! This module owns no input events or widget state. Callers supply modifier state;
//! other modifiers do not change whether the primary command modifier is active.

use winit::keyboard::{Key, ModifiersState, NamedKey};

/// Report Control, independently of Meta, Shift and Alt.
pub fn command_modifier_active(modifiers: ModifiersState) -> bool {
    modifiers.control_key()
}

pub(super) fn context_menu_shortcut(key: Key<&str>, modifiers: ModifiersState) -> bool {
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
