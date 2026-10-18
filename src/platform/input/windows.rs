//! Windows focus/global-local hotkey switching and context-menu blur policy.
//!
//! This state owns only the existing focused bit. Callers supply registration and
//! key-lookup callbacks and retain native resources; callbacks run synchronously,
//! with focus committed before registration and no lock held during resolution.

use livesplit_core::hotkey::Hotkey;

use super::GlobalHotkeyMode;

#[derive(Default)]
pub(crate) struct HotkeyFocus {
    focused: bool,
}

impl HotkeyFocus {
    pub(crate) fn new() -> Self {
        Self { focused: false }
    }

    /// Preserve one registration request per event, including repeated focus.
    pub(crate) fn set_focus(&mut self, focused: bool, change: impl FnOnce(GlobalHotkeyMode)) {
        self.focused = focused;
        change(GlobalHotkeyMode { active: !focused });
    }

    /// Arm only for an opened menu while focused; never clear prior suppression.
    pub(crate) fn context_menu_opened(&self, opened: bool, suppression: &mut bool) {
        if opened && self.focused {
            *suppression = true;
        }
    }
}

pub(crate) fn should_ignore_focus_event(focused: bool, suppression: bool) -> bool {
    !focused && suppression
}

/// Resolve locally only when global registration is inactive, independent of the
/// cached focus bit. Adding a focus check would change the old fallback behavior.
pub(crate) fn focused_hotkey(
    global_active: impl FnOnce() -> bool,
    resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    if global_active() {
        return None;
    }
    resolve()
}
