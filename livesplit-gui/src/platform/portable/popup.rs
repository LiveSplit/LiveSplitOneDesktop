//! Portable popup chrome, parent attributes and visibility operations.
//!
//! Callers own content, placement, focus and native windows on their UI thread.
//! Parent/native handles must remain valid. The runtime retains immutable ancestry
//! through child resource release; backend role destruction can be deferred until
//! the event loop processes closure, independently of Rust ownership release.

use winit::{
    raw_window_handle::RawWindowHandle,
    window::{Window, WindowAttributes},
};

use super::super::win32::WindowHandle as PopupHandle;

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

pub(crate) fn apply_platform_popup_attributes(
    attributes: WindowAttributes,
    _native_owner: Option<PopupHandle>,
    parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    if matches!(parent_window_handle, Some(RawWindowHandle::Wayland(_))) {
        // SAFETY: The UI-thread runner retains the parent's owning ancestry guard
        // before creation through child presentation/window release. The selected
        // Wayland backend owns protocol-role destruction and event-loop ordering.
        unsafe { attributes.with_parent_window(parent_window_handle) }
    } else {
        attributes
    }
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

pub(crate) fn hide_popup_window(_handle: Option<PopupHandle>) {}
