//! Selected production OS-locale detection, independent of language selection.
//!
//! Backends return the existing locale-name observation without owning caches,
//! translations or UI state. Composition owns lazy observation/parsing/fallback
//! and deliberately injects a fixed observation instead of this service in tests.

#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

cfg_select! {
    target_os = "windows" => {
        pub use windows::system_locale;
    }
    // Preserve environment-based observation and leave caching/fallback to the caller.
    // Native locale observation is not implemented by this adapter.
    _ => {
        pub use portable::system_locale;
    }
}
