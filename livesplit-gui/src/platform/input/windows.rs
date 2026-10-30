//! Windows context-menu transitions, independent of widgets and native focus.
//! Callers supply current window modifiers; owner selection and popup placement
//! belong to the runner and focused content. No OS query or state is retained.

use crate::platform::input::control;
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key, ModifiersState, NamedKey},
};

// Windows opens secondary-click menus after button release, as native controls do.
// DefWindowProc generates WM_CONTEXTMENU from WM_RBUTTONUP:
// https://learn.microsoft.com/windows/win32/menurc/wm-contextmenu
pub(crate) const CONTEXT_MENU_MOUSE_STATE: ElementState = ElementState::Released;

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
