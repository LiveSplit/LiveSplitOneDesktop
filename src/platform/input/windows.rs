//! Windows global/local hotkey switching on application activation.
//!
//! Callers supply the Win32 foreground transition and retain the hook. A menu
//! can be the last focused window before switching to the game, so neither a
//! timer-window blur nor a menu selection is sufficient to restore registration.

use crate::platform::input::GlobalHotkeyMode;

pub use crate::platform::input::fallback::focused_hotkey;

#[derive(Default)]
pub struct HotkeyFocus {
    application_active: bool,
}

impl HotkeyFocus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record activation even while a dialog suspends the actual hooks. The
    /// last dialog can then restore the right mode without another OS event.
    pub fn set_application_active(&mut self, active: bool, change: impl FnOnce(GlobalHotkeyMode)) {
        self.application_active = active;
        change(self.global_mode());
    }

    pub fn global_mode(&self) -> GlobalHotkeyMode {
        GlobalHotkeyMode {
            active: !self.application_active,
        }
    }
}
