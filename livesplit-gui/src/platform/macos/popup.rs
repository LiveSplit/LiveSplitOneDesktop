//! AppKit child-panel parenting and closure with the shared software presenter.
//!
//! Popups stay attached to their native owner without making editors child
//! windows. Creation selects a non-activating panel; showing an interactive popup
//! explicitly makes it key so native IME and editing target its own view. Callers
//! retain the entire native ancestry on the UI thread until child presentation
//! resources and windows are released.

use crate::platform::{portable::popup, win32::WindowHandle as PopupHandle};
use winit::{
    raw_window_handle::RawWindowHandle,
    window::{Window, WindowAttributes},
};

pub(crate) use crate::platform::portable::popup::{
    apply_popup_window_appearance, popup_border_enabled, popup_initially_visible,
    popup_panel_radius, popup_shadow_enabled, popup_window_handle,
};

pub(crate) fn apply_platform_popup_attributes(
    attributes: WindowAttributes,
    _native_owner: Option<PopupHandle>,
    parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    if matches!(parent_window_handle, Some(RawWindowHandle::AppKit(_))) {
        // SAFETY: Runner retains the owning native ancestry before creating
        // this child and through its presenter/window release. The raw NSView
        // belongs to that live parent on this UI thread; AppKit/winit own the
        // child relationship and remove it during native window teardown.
        unsafe { attributes.with_parent_window(parent_window_handle) }
    } else {
        attributes
    }
}

pub(crate) fn show_popup_window(window: &dyn Window, handle: Option<PopupHandle>, focusable: bool) {
    popup::show_popup_window(window, handle, focusable);

    if focusable {
        // Preserve native keyboard/IME focus for editable popups. Owner-routed
        // raw keys alone cannot start composition in a panel's text field: its
        // own NSView owns the native input-method session and cursor geometry.
        // Focus only after registration and presenter setup, never on creation
        // or later frames. Passive tooltips must keep their owner's key window.
        window.focus_window();
    }
}

pub(crate) fn hide_popup_window(window: &dyn Window, _handle: Option<PopupHandle>) {
    // AppKit never used the X11 unmap barrier. Preserve native-handle diagnostics
    // while leaving visibility/destruction to the existing window teardown.
    popup::with_closing_popup_handle(window, |_| {});
}
