//! Linux global and focused timer shortcut routing.
//!
//! The application suspends shortcuts while editing. Focus changes alone do
//! not change native registrations on either X11 or Wayland.

pub use crate::platform::input::portable::{HotkeyFocus, should_ignore_focus_event};
use livesplit_core::hotkey::Hotkey;

/// Use saved bindings for events delivered to the timer if hook construction
/// failed. A live evdev or X11 hook owns delivery even during a registration
/// error: some bindings can still fire. Checking presence also avoids taking
/// the native hook lock on ordinary Linux key presses.
pub fn focused_hotkey(
    global_hook: Option<impl FnOnce() -> bool>,
    resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    if global_hook.is_none() {
        resolve()
    } else {
        None
    }
}
