//! Linux input selection using the shared implementation.
//!
//! Reuse the existing registration policy without changing focus or suppression.
//! The application retains hotkey ownership and explicit auxiliary-window suspension.

pub use crate::platform::input::portable::{
    HotkeyFocus, focused_hotkey, should_ignore_focus_event,
};
