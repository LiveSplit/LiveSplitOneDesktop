//! Main-window hotkey focus policy and core registration/query adapters.
//!
//! Concrete windows retain timer commands and popup action dispatch. Backends own
//! activation decisions and determine whether facility callbacks run; no
//! portable focus operation may acquire the hotkey lock. Callers borrow existing
//! storage on the UI thread and never retain its mutex guard across callbacks.

use livesplit_core::{HotkeySystem, event::CommandSink};
use livesplit_gui::diagnostics;
use std::sync::Mutex;

#[cfg(any(target_os = "windows", target_os = "macos", test))]
mod fallback;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(not(target_os = "windows"), test))]
mod portable;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(test)]
mod tests;

cfg_select! {
    target_os = "windows" => {
        pub use windows::{HotkeyFocus, focused_hotkey};
    }
    target_os = "linux" => {
        pub use linux::{HotkeyFocus, focused_hotkey};
    }
    target_os = "macos" => {
        // Available global hooks remain active independently of timer focus. If native
        // permission or hook creation fails, key events reaching the timer can use the
        // saved bindings locally. The application suspends both paths while auxiliary
        // windows or native dialogs own input; this backend adds no polling or retries.
        pub use fallback::focused_hotkey;
        pub use portable::HotkeyFocus;
    }
    _ => {
        pub use portable::{HotkeyFocus, focused_hotkey};
    }
}

/// Backend-selected registration intent, interpreted only by the facility adapter.
///
/// One boolean represents the two valid modes. The private field prevents window
/// code from deciding platform activation policy or manufacturing a mode itself.
pub struct GlobalHotkeyMode {
    active: bool,
}

impl GlobalHotkeyMode {
    #[cfg(test)]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Temporary application-window suspension overrides a backend's ordinary
    /// focus policy without losing the policy needed when the window closes.
    pub fn unless_suspended(self, suspended: bool) -> Self {
        Self {
            active: self.active && !suspended,
        }
    }
}

/// Apply the registration operation while holding the hotkey lock.
///
/// The backend invokes this only after committing focus state. Failure is
/// diagnostic only: losing global shortcuts must not stop the timer. The guard
/// ends before reporting, and a later activation change may retry registration.
pub fn apply_global_hotkey_mode<S>(system: &Mutex<HotkeySystem<S>>, mode: GlobalHotkeyMode)
where
    S: CommandSink + Clone + Send + 'static,
{
    let result = if !mode.active {
        system
            .lock()
            .expect("hotkey system lock should not be poisoned")
            .deactivate()
    } else {
        system
            .lock()
            .expect("hotkey system lock should not be poisoned")
            .activate()
    };

    if let Err(error) = result {
        diagnostics::report(format_args!(
            "Cannot set global hotkeys active={}: {error}",
            mode.active
        ));
    }
}

/// Sample activation once and release the guard before any key resolver runs.
pub fn global_hotkeys_active<S>(system: &Mutex<HotkeySystem<S>>) -> bool
where
    S: CommandSink + Clone + Send + 'static,
{
    system
        .lock()
        .expect("hotkey system lock should not be poisoned")
        .is_active()
}
