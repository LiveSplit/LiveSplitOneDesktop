//! Command-key, dialog and context-menu conventions for AppKit input.

use crate::interaction::{
    bindings::{DialogKeyAction, popup::Policy},
    events::{ElementState, Key, KeyEvent, ModifiersState, NamedKey, Navigation},
};

/// Command-bracket is also a native menu equivalent. Chromium delays the
/// Command-arrow aliases until content has had a chance to move the caret.
/// See chrome/browser/global_keyboard_shortcuts_mac.mm.
pub fn navigation_key(
    key: Key<&str>,
    modifiers: ModifiersState,
    editing: impl FnOnce() -> bool,
) -> Option<Navigation> {
    if modifiers != ModifiersState::META {
        return None;
    }
    match key {
        Key::Character("[") => Some(Navigation::Back),
        Key::Character("]") => Some(Navigation::Forward),
        Key::Named(NamedKey::ArrowLeft) => (!editing()).then_some(Navigation::Back),
        Key::Named(NamedKey::ArrowRight) => (!editing()).then_some(Navigation::Forward),
        _ => None,
    }
}

/// AppKit's discrete Swipe events have unit deltas and left is positive.
/// Only a horizontal swipe chooses history; ordinary scrollWheel deltas
/// and momentum never reach this binding.
pub(crate) fn swipe_navigation(horizontal: f64, vertical: f64) -> Option<Navigation> {
    if vertical != 0.0 {
        return None;
    }
    if horizontal > 0.0 {
        Some(Navigation::Back)
    } else if horizontal < 0.0 {
        Some(Navigation::Forward)
    } else {
        None
    }
}

/// Report Command (Meta), independently of Control, Shift and Alt.
pub fn command_modifier_active(modifiers: ModifiersState) -> bool {
    // The Meta modifier represents Command on macOS.
    modifiers.meta_key()
}

pub(crate) fn context_menu_shortcut(key: Key<&str>, modifiers: ModifiersState) -> bool {
    // Honor an explicit Menu key from an external keyboard, but do not import
    // Windows/Linux Shift+F10 or intercept VoiceOver's configurable modifier.
    // VoiceOver owns VO+Shift+M and delivers secondary-click/accessibility input:
    // https://support.apple.com/guide/voiceover/control-your-mac-with-keyboard-commands-vo2681/mac
    matches!(key, Key::Named(NamedKey::ContextMenu)) && modifiers.is_empty()
}

// macOS menus accept Space as well as Return. Editable suggestions keep Space
// for text regardless of this menu convention.
// https://chromium.googlesource.com/chromium/src/+/refs/heads/main/ui/views/controls/menu/menu_controller.cc
pub(crate) const POPUP_POLICY: Policy = Policy {
    space_accepts_menus: true,
    alt_f10_cancels_menus: false,
    // NSView presents its context menu from rightMouseDown:.
    // https://developer.apple.com/documentation/appkit/nsview
    context_menu_mouse_state: ElementState::Pressed,
};

pub(crate) fn context_menu_requested(event: &KeyEvent, modifiers: ModifiersState) -> bool {
    event.state == ElementState::Pressed
        && !event.repeat
        && context_menu_shortcut(event.logical_key.as_ref(), modifiers)
}

// Text editing and dialog cancellation share this native binding. Keep exact
// modifiers so Shift/Option variants and VoiceOver chords retain their meaning.
pub(crate) fn command_cancel(text: &str, modifiers: ModifiersState) -> bool {
    text == "." && modifiers == ModifiersState::META
}

/// Return selects the configured default independently of button focus; Space
/// remains with the focused control. Escape and Command-period cancel a dialog.
/// https://developer.apple.com/library/archive/documentation/Accessibility/Conceptual/AccessibilityMacOSX/OSXAXKeyboardShortcuts.html
pub fn dialog_key_action(
    key: Key<&str>,
    modifiers: ModifiersState,
    _footer_has_focus: bool,
) -> DialogKeyAction {
    if matches!(&key, Key::Character(text) if command_cancel(text, modifiers)) {
        return DialogKeyAction::Cancel;
    }

    match key {
        Key::Named(NamedKey::Enter) if modifiers.is_empty() => DialogKeyAction::Default,
        Key::Named(NamedKey::Escape) if modifiers.is_empty() => DialogKeyAction::Cancel,
        // Modified named activation keys must not fall through to a button.
        // Space remains widget input even with Option: a text field may receive
        // Option-space as ordinary non-breaking-space text from the layout.
        Key::Named(NamedKey::Enter | NamedKey::Escape) if !modifiers.is_empty() => {
            DialogKeyAction::Ignore
        }
        _ => DialogKeyAction::Widget,
    }
}
