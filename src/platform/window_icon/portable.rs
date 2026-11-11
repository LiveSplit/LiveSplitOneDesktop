//! Non-Windows application window icons constructed from cached RGBA pixels.
//!
//! The icon is validated once and then shared: clones of a `WindowIcon` share
//! its pixels, so the window definitions the runner requests on every window
//! sync carry it without copying. Decoding is process-cached by the lower
//! app_icon service. No native window is created; decoding or validation
//! failure leaves windows without an icon.

use crate::platform::app_icon;
use livesplit_gui::{WindowIcon, diagnostics};
use std::sync::OnceLock;

/// The application icon for every window's title bar and task switcher entry.
pub fn main_window_icon() -> Option<WindowIcon> {
    // Process-wide like the decoded pixels it is built from: both are
    // immutable once initialized and identical for every window.
    static ICON: OnceLock<Option<WindowIcon>> = OnceLock::new();

    ICON.get_or_init(|| {
        let (rgba, width, height) = app_icon::decoded_rgba()?;

        WindowIcon::from_rgba(rgba.clone(), *width, *height)
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot use the application icon: {error}"));
            })
            .ok()
    })
    .clone()
}
