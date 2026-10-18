//! Settings availability for the existing non-Windows application backend.
//!
//! The portable renderer has no acceleration setting to offer. Existing saved
//! preferences stay owned by configuration and must not be cleared by this query.

pub(crate) fn offers_hardware_acceleration_setting() -> bool {
    false
}
