//! Main-window hotkey focus policy and core registration/query adapters.
//!
//! Concrete windows retain timer commands and popup action dispatch. Backends own
//! focus/suppression decisions and determine whether facility callbacks run; no
//! portable focus operation may acquire the hotkey lock. Callers borrow existing
//! storage on the UI thread and never retain its mutex guard across callbacks.

use std::sync::Mutex;

use livesplit_core::{HotkeySystem, event::CommandSink};

#[cfg(any(not(target_os = "windows"), test))]
mod portable;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(test)]
mod tests;

#[cfg(not(target_os = "windows"))]
pub use portable::{HotkeyFocus, focused_hotkey, should_ignore_focus_event};
#[cfg(target_os = "windows")]
pub use windows::{HotkeyFocus, focused_hotkey, should_ignore_focus_event};

/// Backend-selected registration intent, interpreted only by the facility adapter.
///
/// One boolean represents the two valid modes. The private field prevents window
/// code from deciding platform activation policy or manufacturing a mode itself.
pub struct GlobalHotkeyMode {
    active: bool,
}

/// Apply the registration operation while holding the hotkey lock.
///
/// The backend invokes this only after committing focus state. Registration errors
/// are currently discarded (see todo.md). The guard ends with the call.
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

    let _ = result;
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
