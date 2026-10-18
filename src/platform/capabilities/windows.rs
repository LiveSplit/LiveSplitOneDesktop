//! Settings availability for the existing Windows application backend.
//!
//! Acceleration is implemented here, so its preference is offered regardless of
//! current device availability. Rendering retains device discovery and fallback.

pub(crate) fn offers_hardware_acceleration_setting() -> bool {
    true
}
