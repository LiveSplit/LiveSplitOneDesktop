//! Selected production OS-locale detection, independent of language selection.
//!
//! Backends report language tags in preference order. Localization owns the
//! translation match and fallback, and observes the platform only once.

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

cfg_select! {
    target_os = "macos" => {
        // Finder launches need not inherit a shell locale. Read the user's
        // ordered language preferences through CFLocaleCopyPreferredLanguages.
        pub use sys_locale::get_locales as system_locales;
    }
    target_os = "windows" => {
        pub use windows::system_locale as system_locales;
    }
    _ => {
        pub use portable::system_locale as system_locales;
    }
}
