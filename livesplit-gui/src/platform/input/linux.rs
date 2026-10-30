//! Linux context-menu activation without native or widget state.
//! Callers provide window modifiers. X11 and Wayland use the same toolkit key
//! bindings; focus, grabs and native placement remain with their popup backends.

use crate::platform::input::control;
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::ModifiersState,
};

// GTK and Chrome on both X11 and Wayland open secondary-click menus on press.
pub(crate) const CONTEXT_MENU_MOUSE_STATE: ElementState = ElementState::Pressed;

pub(crate) fn context_menu_requested(event: &KeyEvent, modifiers: ModifiersState) -> bool {
    // GTK binds Menu and Shift+F10 as key-press actions (no release modifier).
    // https://github.com/GNOME/gtk/blob/gtk-3-24/gtk/gtkwidget.c
    event.state == ElementState::Pressed
        && !event.repeat
        && control::context_menu_shortcut(event.logical_key.as_ref(), modifiers)
}
