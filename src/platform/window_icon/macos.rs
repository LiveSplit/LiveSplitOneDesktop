//! macOS window icon selection using the shared implementation.
//!
//! Preserve the existing PNG window attribute without creating native windows.
//! Application icons and backend-specific shell integration remain separate.

pub use crate::platform::window_icon::portable::with_main_window_icon;
