//! Shared popup chrome, visibility operations and native-handle diagnostics.
//!
//! Callers own content, placement, focus and native windows on their UI thread.
//! Parent/native handles must remain valid. The runtime retains immutable ancestry
//! through child resource release; backend role destruction can be deferred until
//! the event loop processes closure, independently of Rust ownership release.

use crate::{
    diagnostics,
    platform::{
        backend::NativeWindow,
        windowing::{NativeWindowOps, win32::WindowHandle as PopupHandle},
    },
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Preserve configure-driven mapping rather than Windows' explicit-show policy.
pub(crate) fn popup_initially_visible() -> bool {
    true
}

/// Retained decorations for a popup whose surface exposes its own pixels.
pub(crate) const POPUP_CHROME: crate::popup::PopupChrome = crate::popup::PopupChrome {
    rounded: true,
    border: true,
    interactive_shadow: true,
};

pub(crate) fn popup_window_handle(_window: &NativeWindow) -> Option<PopupHandle> {
    None
}

pub(crate) fn show_popup_window(
    window: &NativeWindow,
    _handle: Option<PopupHandle>,
    _focusable: bool,
) {
    window.set_visible(true);
}

/// Validate the native closing handle before invoking a backend's visibility policy.
/// The caller retains the window throughout this synchronous callback; no handle
/// escapes into a deferred operation. Failed observation retains its diagnostic.
pub(crate) fn with_closing_popup_handle(
    window: &NativeWindow,
    apply: impl FnOnce(RawWindowHandle),
) {
    match window.window_handle() {
        Ok(handle) => apply(handle.as_raw()),
        Err(error) => diagnostics::report(format_args!(
            "Cannot hide closing popup {:?}: native handle unavailable: {error}",
            window.id()
        )),
    }
}
