//! macOS popup attributes and closure policy with the existing software path.
//!
//! Keep the current unparented window attributes and deferred destruction. This
//! adapter does not provide AppKit child panels or change native focus behavior.
//! Callers retain the UI-thread window and own popup contents and ancestry.

use crate::platform::{portable::popup, win32::WindowHandle as PopupHandle};
use winit::{
    raw_window_handle::RawWindowHandle,
    window::{Window, WindowAttributes},
};

pub(crate) use crate::platform::portable::popup::{
    apply_popup_window_appearance, popup_border_enabled, popup_initially_visible,
    popup_panel_radius, popup_shadow_enabled, popup_window_handle, show_popup_window,
};

pub(crate) fn apply_platform_popup_attributes(
    attributes: WindowAttributes,
    _native_owner: Option<PopupHandle>,
    _parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    attributes
}

pub(crate) fn hide_popup_window(window: &dyn Window, _handle: Option<PopupHandle>) {
    // AppKit never used the X11 unmap barrier. Preserve native-handle diagnostics
    // while leaving visibility/destruction to the existing window teardown.
    popup::with_closing_popup_handle(window, |_| {});
}
