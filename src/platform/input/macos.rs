//! macOS hotkey registration and local fallback policy.
//!
//! Available global hooks remain active independently of timer focus. If native
//! permission or hook creation fails, key events reaching the timer can use the
//! saved bindings locally. The application suspends both paths while auxiliary
//! windows or native dialogs own input; this backend adds no polling or retries.

pub use crate::platform::input::{
    fallback::focused_hotkey,
    portable::{HotkeyFocus, should_ignore_focus_event},
};
