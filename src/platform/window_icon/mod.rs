//! Selects the application's per-window icon for native window definitions.
//!
//! Callers can request it on every window sync. About owns its use of the
//! decoded artwork independently of which icon the window system accepts.

cfg_select! {
    target_os = "windows" => {
        mod windows;
        pub use windows::main_window_icon;
    }
    target_os = "macos" => {
        /// AppKit uses the bundle's AppIcon.icns for Finder and the Dock.
        /// It ignores per-window icons, so window creation needs no pixels.
        pub const fn main_window_icon() -> Option<livesplit_gui::WindowIcon> {
            None
        }
    }
    _ => {
        mod portable;
        pub use portable::main_window_icon;
    }
}
