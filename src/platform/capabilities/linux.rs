//! Linux capabilities selection using the shared implementation.
//!
//! The software presenter offers no acceleration switch. Saved configuration is
//! untouched, and capability selection does not query or allocate native state.

pub use crate::platform::capabilities::portable::{
    offers_hardware_acceleration_setting, supports_drag_resize_window,
};
