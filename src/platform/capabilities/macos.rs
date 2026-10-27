//! macOS capabilities selection using the shared implementation.
//!
//! The software presenter offers no acceleration switch. Saved configuration is
//! untouched, and capability selection does not query or allocate native state.

pub use crate::platform::capabilities::portable::offers_hardware_acceleration_setting;

/// Winit's AppKit backend tracks borderless resize gestures from primary-button
/// presses. Keep the timer's normal edge hit testing without a rounded frame.
pub fn supports_drag_resize_window() -> bool {
    true
}
