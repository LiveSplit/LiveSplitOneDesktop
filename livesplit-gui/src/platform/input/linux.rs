//! Linux context-menu shortcut activation without native or widget state.
//! Callers provide window modifiers. X11 and Wayland use the same toolkit key
//! bindings; focus, grabs and native placement remain with their popup backends.

use crate::platform::input::control;
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::ModifiersState,
};

pub(crate) fn context_menu_requested(event: &KeyEvent, modifiers: ModifiersState) -> bool {
    // GTK binds Menu and Shift+F10 as key-press actions (no release modifier).
    // https://github.com/GNOME/gtk/blob/gtk-3-24/gtk/gtkwidget.c
    event.state == ElementState::Pressed
        && !event.repeat
        && control::context_menu_shortcut(event.logical_key.as_ref(), modifiers)
}
