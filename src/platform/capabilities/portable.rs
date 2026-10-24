//! Settings availability for the existing non-Windows application backend.
//!
//! The portable renderer has no acceleration setting to offer. Existing saved
//! preferences stay owned by configuration and must not be cleared by this query.

pub fn offers_hardware_acceleration_setting() -> bool {
    false
}

/// Preserve the timer's existing explicit resize-drag path on these backends.
#[cfg(not(target_os = "macos"))]
pub fn supports_drag_resize_window() -> bool {
    true
}
