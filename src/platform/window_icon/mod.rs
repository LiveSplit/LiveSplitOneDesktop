//! Selected application window-icon attribute construction.
//!
//! Backends own resource/PNG choice and existing cache/clone policy. Concrete
//! windows retain all creation, visibility and lifetime decisions; these helpers
//! consume attributes without creating a native window or changing other fields.

#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(target_os = "windows"))]
pub use portable::with_main_window_icon;
#[cfg(target_os = "windows")]
pub use windows::with_main_window_icon;
