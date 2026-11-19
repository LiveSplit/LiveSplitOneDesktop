//! Portable no-op main-window focus switching and local-hotkey lookup.
//!
//! Global registration remains governed by its existing core backend. This value
//! owns no focus/native resources and skips focus/resolver callbacks. Explicit
//! auxiliary-window suspension still disables global hooks; closing the last
//! window restores the core backend's normally active global registrations.

use crate::platform::input::GlobalHotkeyMode;

// Linux and macOS share this focus policy and supply their own local routing.
#[cfg(any(not(any(target_os = "macos", target_os = "linux")), test))]
use livesplit_core::hotkey::Hotkey;

#[derive(Default)]
pub struct HotkeyFocus;

impl HotkeyFocus {
    pub fn new() -> Self {
        Self
    }

    pub fn set_focus(&mut self, _focused: bool, _change: impl FnOnce(GlobalHotkeyMode)) {}

    /// Focus does not switch global/local handling on these backends. Explicit
    /// application-window suspension is applied separately to this normal mode.
    pub fn global_mode(&self) -> GlobalHotkeyMode {
        GlobalHotkeyMode { active: true }
    }

    pub fn context_menu_opened(&self, _opened: bool, _suppression: &mut bool) {}
}

pub fn should_ignore_focus_event(_focused: bool, _suppression: bool) -> bool {
    false
}

#[cfg(any(not(any(target_os = "macos", target_os = "linux")), test))]
pub fn focused_hotkey(
    _global_hook: Option<impl FnOnce() -> bool>,
    _resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    None
}
