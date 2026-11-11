//! Selected application window icon.
//!
//! Backends own resource/PNG choice and existing cache/clone policy. Concrete
//! windows retain all creation, visibility and lifetime decisions; these helpers
//! describe the icon without creating a native window.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::main_window_icon;
#[cfg(target_os = "macos")]
pub use macos::main_window_icon;
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub use portable::main_window_icon;
#[cfg(target_os = "windows")]
pub use windows::main_window_icon;
