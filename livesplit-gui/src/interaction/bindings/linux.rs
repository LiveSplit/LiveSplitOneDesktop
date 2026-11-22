//! Linux context-menu conventions over normalized input. Native routing belongs to the window backend.

use crate::{
    interaction::bindings::{control, popup::Policy},
    interaction::events::{ElementState, KeyEvent, ModifiersState},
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
