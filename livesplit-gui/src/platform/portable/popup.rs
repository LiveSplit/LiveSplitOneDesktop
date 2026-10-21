//! Shared popup chrome, visibility operations and native-handle diagnostics.
//!
//! Callers own content, placement, focus and native windows on their UI thread.
//! Parent/native handles must remain valid. The runtime retains immutable ancestry
//! through child resource release; backend role destruction can be deferred until
//! the event loop processes closure, independently of Rust ownership release.

use crate::{diagnostics, platform::win32::WindowHandle as PopupHandle};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

/// Preserve configure-driven mapping rather than Windows' explicit-show policy.
pub(crate) fn popup_initially_visible() -> bool {
    true
}

pub(crate) fn popup_panel_radius(radius: f32) -> f32 {
    radius
}

pub(crate) fn popup_border_enabled(_focusable: bool) -> bool {
    true
}

pub(crate) fn popup_shadow_enabled(_focusable: bool) -> bool {
    true
}

pub(crate) fn apply_popup_window_appearance(_window: &dyn Window, _radius: f32) {}

pub(crate) fn popup_window_handle(_window: &dyn Window) -> Option<PopupHandle> {
    None
}

pub(crate) fn show_popup_window(
    window: &dyn Window,
    _handle: Option<PopupHandle>,
    _focusable: bool,
) {
    window.set_visible(true);
}

/// Validate the native closing handle before invoking a backend's visibility policy.
/// The caller retains the window throughout this synchronous callback; no handle
/// escapes into a deferred operation. Failed observation retains its diagnostic.
pub(crate) fn with_closing_popup_handle(window: &dyn Window, apply: impl FnOnce(RawWindowHandle)) {
    match window.window_handle() {
        Ok(handle) => apply(handle.as_raw()),
        Err(error) => diagnostics::report(format_args!(
            "Cannot hide closing popup {:?}: native handle unavailable: {error}",
            window.id()
        )),
    }
}
