//! Selected production OS-locale detection, independent of language selection.
//!
//! Backends return the existing locale-name observation without owning caches,
//! translations or UI state. Composition owns lazy observation/parsing/fallback
//! and deliberately injects a fixed observation instead of this service in tests.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::system_locale;
#[cfg(target_os = "macos")]
pub use macos::system_locale;
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub use portable::system_locale;
#[cfg(target_os = "windows")]
pub use windows::system_locale;
