//! Selected application window icon.
//!
//! Backends own resource/PNG choice and existing cache/clone policy. Concrete
//! windows retain all creation, visibility and lifetime decisions; these helpers
//! describe the icon without creating a native window.

#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

cfg_select! {
    target_os = "windows" => {
        pub use windows::main_window_icon;
    }
    // Preserve the existing PNG window attribute without creating native windows.
    // Application icons and backend-specific shell integration remain separate.
    _ => {
        pub use portable::main_window_icon;
    }
}
