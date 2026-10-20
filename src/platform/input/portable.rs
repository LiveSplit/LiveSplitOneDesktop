//! Portable no-op main-window focus switching and local-hotkey lookup.
//!
//! Global registration remains governed by its existing core backend. This value
//! owns no focus/native resources and must skip registration/activation/resolver
//! callbacks entirely. Callers retain suppression and normal event delivery.

use crate::platform::input::GlobalHotkeyMode;
use livesplit_core::hotkey::Hotkey;

#[derive(Default)]
pub struct HotkeyFocus;

impl HotkeyFocus {
    pub fn new() -> Self {
        Self
    }

    pub fn set_focus(&mut self, _focused: bool, _change: impl FnOnce(GlobalHotkeyMode)) {}

    /// A new facility retains the core backend's activation policy here, just
    /// as it does for ordinary focus changes; only Windows switches global hooks.
    pub fn reapply(&self, _change: impl FnOnce(GlobalHotkeyMode)) {}

    pub fn context_menu_opened(&self, _opened: bool, _suppression: &mut bool) {}
}

pub fn should_ignore_focus_event(_focused: bool, _suppression: bool) -> bool {
    false
}

pub fn focused_hotkey(
    _global_active: impl FnOnce() -> bool,
    _resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    None
}
