//! Portable no-op main-window focus switching and local-hotkey lookup.
//!
//! Global registration remains governed by its existing core backend. This value
//! owns no focus/native resources and must skip registration/activation/resolver
//! callbacks entirely. Callers retain suppression and normal event delivery.

use livesplit_core::hotkey::Hotkey;

use super::GlobalHotkeyMode;

#[derive(Default)]
pub(crate) struct HotkeyFocus;

impl HotkeyFocus {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn set_focus(&mut self, _focused: bool, _change: impl FnOnce(GlobalHotkeyMode)) {}

    pub(crate) fn context_menu_opened(&self, _opened: bool, _suppression: &mut bool) {}
}

pub(crate) fn should_ignore_focus_event(_focused: bool, _suppression: bool) -> bool {
    false
}

pub(crate) fn focused_hotkey(
    _global_active: impl FnOnce() -> bool,
    _resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    None
}
