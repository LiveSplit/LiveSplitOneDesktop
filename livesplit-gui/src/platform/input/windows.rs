//! Windows context-menu transitions, independent of widgets and native focus.
//! Callers supply current window modifiers; owner selection and popup placement
//! belong to the runner and focused content. No OS query or state is retained.

use crate::{
    interaction::events::{ElementState, Key, KeyEvent, ModifiersState, NamedKey},
    platform::input::{control, editing, popup::Policy},
};

// Windows edit controls and Chromium on Windows undo with Alt+Backspace.
// https://chromium.googlesource.com/chromium/src/+/refs/heads/main/third_party/blink/renderer/core/editing/editing_behavior.cc
pub(crate) const EDITING_POLICY: editing::Policy = editing::Policy {
    alt_backspace_undoes: true,
    ctrl_shift_backspace_kills_line: false,
};

// Chrome's Windows menus accept Return; Alt/F10 leave menu mode. Space remains
// available to embedded controls and prefix selection rather than invoking rows.
// https://chromium.googlesource.com/chromium/src/+/refs/heads/main/ui/views/controls/menu/menu_controller.cc
pub(crate) const POPUP_POLICY: Policy = Policy {
    space_accepts_menus: false,
    alt_f10_cancels_menus: true,
    // DefWindowProc generates WM_CONTEXTMENU from WM_RBUTTONUP.
    // https://learn.microsoft.com/windows/win32/menurc/wm-contextmenu
    context_menu_mouse_state: ElementState::Released,
};

pub(crate) fn context_menu_requested(event: &KeyEvent, modifiers: ModifiersState) -> bool {
    // DefWindowProc generates the Menu-key request after press/release, whereas
    // Shift+F10 activates on key down. Opening Menu on down would transfer focus
    // before its release and differs from ordinary Windows controls.
    // https://learn.microsoft.com/windows/win32/menurc/wm-contextmenu
    let state = if event.logical_key == Key::Named(NamedKey::ContextMenu) {
        ElementState::Released
    } else {
        ElementState::Pressed
    };

    event.state == state
        && !event.repeat
        && control::context_menu_shortcut(event.logical_key.as_ref(), modifiers)
}
