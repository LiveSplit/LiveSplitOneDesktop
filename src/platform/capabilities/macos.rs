//! macOS capabilities selection using the shared implementation.
//!
//! The software presenter offers no acceleration switch. Saved configuration is
//! untouched, and capability selection does not query or allocate native state.

pub use crate::platform::capabilities::portable::offers_hardware_acceleration_setting;

/// AppKit's titled window owns edge resizing before content receives a click.
/// Never show an in-content resize cursor or invoke winit's unsupported drag.
pub fn supports_drag_resize_window() -> bool {
    false
}
