//! Linux context-menu activation without native or widget state.
//! Callers provide window modifiers. X11 and Wayland use the same toolkit key
//! bindings; focus, grabs and native placement remain with their popup backends.

use crate::platform::input::{control, popup::Policy};
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::ModifiersState,
};

// X11 and Wayland share Chrome's menu-key policy. Protocol-specific grabs and
// focus restoration remain in the native popup backend.
pub(crate) const POPUP_POLICY: Policy = Policy {
    space_accepts_menus: false,
    alt_f10_cancels_menus: false,
    context_menu_mouse_state: ElementState::Pressed,
};

pub(crate) fn context_menu_requested(event: &KeyEvent, modifiers: ModifiersState) -> bool {
    // GTK binds Menu and Shift+F10 as key-press actions (no release modifier).
    // https://github.com/GNOME/gtk/blob/gtk-3-24/gtk/gtkwidget.c
    event.state == ElementState::Pressed
        && !event.repeat
        && control::context_menu_shortcut(event.logical_key.as_ref(), modifiers)
}
