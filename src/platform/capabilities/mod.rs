//! Availability of application settings implemented by the selected backend.
//!
//! This describes offered application features, not current hardware health or
//! device discovery. Settings widgets retain preference state, labels and layout;
//! querying availability must not allocate, touch native resources or mutate state.

#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

// Only Windows currently implements an accelerated backend. Keep the
// stored choice intact on other platforms, but do not offer a no-op switch.
#[cfg(not(target_os = "windows"))]
pub use portable::offers_hardware_acceleration_setting;
#[cfg(target_os = "windows")]
pub use windows::offers_hardware_acceleration_setting;
