//! Settings availability for the existing Windows application backend.
//!
//! Acceleration is implemented here, so its preference is offered regardless of
//! current device availability. Rendering retains device discovery and fallback.

pub fn offers_hardware_acceleration_setting() -> bool {
    true
}

/// Borderless timer edges use winit's supported native resize-drag operation.
pub fn supports_drag_resize_window() -> bool {
    true
}
