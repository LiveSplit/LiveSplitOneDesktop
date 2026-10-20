//! Windows focus/global-local hotkey switching and context-menu blur policy.
//!
//! This state owns only the existing focused bit. Callers supply registration and
//! key-lookup callbacks and retain native resources; callbacks run synchronously,
//! with focus committed before registration and no lock held during resolution.

use crate::platform::input::GlobalHotkeyMode;
use livesplit_core::hotkey::Hotkey;

#[derive(Default)]
pub struct HotkeyFocus {
    focused: bool,
}

impl HotkeyFocus {
    pub fn new() -> Self {
        Self { focused: false }
    }

    /// Preserve one registration request per event, including repeated focus.
    pub fn set_focus(&mut self, focused: bool, change: impl FnOnce(GlobalHotkeyMode)) {
        self.focused = focused;
        self.reapply(change);
    }

    /// Apply the recorded timer focus to a newly initialized hotkey facility.
    /// A Settings retry is not a focus event: Settings may still own focus when
    /// the user switches directly to another application after applying it.
    pub fn reapply(&self, change: impl FnOnce(GlobalHotkeyMode)) {
        change(GlobalHotkeyMode {
            active: !self.focused,
        });
    }

    /// Arm only for an opened menu while focused; never clear prior suppression.
    pub fn context_menu_opened(&self, opened: bool, suppression: &mut bool) {
        if opened && self.focused {
            *suppression = true;
        }
    }
}

pub fn should_ignore_focus_event(focused: bool, suppression: bool) -> bool {
    !focused && suppression
}

/// Resolve locally only when global registration is inactive, independent of the
/// cached focus bit. Adding a focus check would change the old fallback behavior.
pub fn focused_hotkey(
    global_active: impl FnOnce() -> bool,
    resolve: impl FnOnce() -> Option<Hotkey>,
) -> Option<Hotkey> {
    if global_active() {
        return None;
    }

    resolve()
}
