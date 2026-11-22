//! Availability of application settings implemented by the selected backend.
//!
//! This describes offered application features, not current hardware health or
//! device discovery. Settings widgets retain preference state, labels and layout;
//! querying availability must not allocate, touch native resources or mutate state.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

// Only Windows currently implements an accelerated backend. Keep the
// stored choice intact on other platforms, but do not offer a no-op switch.
cfg_select! {
    target_os = "windows" => {
        pub use windows::{offers_hardware_acceleration_setting, supports_drag_resize_window};
    }
    target_os = "macos" => {
        pub use macos::{offers_hardware_acceleration_setting, supports_drag_resize_window};
    }
    // The software presenter offers no acceleration switch. Saved configuration is
    // untouched, and capability selection does not query or allocate native state.
    _ => {
        pub use portable::{offers_hardware_acceleration_setting, supports_drag_resize_window};
    }
}
