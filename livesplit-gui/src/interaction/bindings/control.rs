//! Control-key dialog and context-menu conventions shared by Windows and Linux.

use crate::interaction::{
    bindings::DialogKeyAction,
    events::{Key, ModifiersState, NamedKey, Navigation},
};

/// Chromium binds Alt and AltGr with the horizontal arrows on Windows and
/// Linux. Match only the normalized AltGr modifier; Ctrl+Alt can be a
/// distinct user binding. See chrome/browser/ui/accelerator_table.cc.
pub fn navigation_key(
    key: Key<&str>,
    modifiers: ModifiersState,
    _editing: impl FnOnce() -> bool,
) -> Option<Navigation> {
    if modifiers != ModifiersState::ALT && modifiers != ModifiersState::ALT_GRAPH {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(Navigation::Back),
        Key::Named(NamedKey::ArrowRight) => Some(Navigation::Forward),
        _ => None,
    }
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
