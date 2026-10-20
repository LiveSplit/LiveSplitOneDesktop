//! Portable popup chrome, parent attributes and visibility operations.
//!
//! Callers own content, placement, focus and native windows on their UI thread.
//! Parent/native handles must remain valid. The runtime retains immutable ancestry
//! through child resource release; backend role destruction can be deferred until
//! the event loop processes closure, independently of Rust ownership release.

use crate::{diagnostics, platform::win32::WindowHandle as PopupHandle};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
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

pub(crate) fn hide_popup_window(window: &dyn Window, _handle: Option<PopupHandle>) {
    match window.window_handle() {
        Ok(handle) => hide_x11_popup(handle.as_raw(), || window.set_visible(false)),
        Err(error) => diagnostics::report(format_args!(
            "Cannot hide closing popup {:?}: native handle unavailable: {error}",
            window.id()
        )),
    }
}

fn hide_x11_popup(handle: RawWindowHandle, hide: impl FnOnce()) {
    // In winit 0.31, X11 Drop queues DestroyWindow without flushing it. An owner
    // that immediately opens a synchronous portal chooser can therefore leave
    // the old menu painted above that chooser until it returns. set_visible(false)
    // explicitly unmaps and flushes before the owner callback starts. Keep this
    // barrier while destruction can be deferred; other protocols retain their
    // existing close policy (Wayland does not support set_visible).
    if matches!(handle, RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) {
        hide();
    }
}

#[cfg(test)]
mod tests {
    //! The close barrier is X11-specific; fake tokens never reach native APIs.
    use crate::platform::portable::popup::*;
    use std::{cell::Cell, num::NonZeroU32, ptr::NonNull};
    use winit::raw_window_handle::{
        AppKitWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
    };

    #[test]
    fn only_x11_requires_hiding_before_the_owner_can_block() {
        for (handle, expected) in [
            (RawWindowHandle::Xlib(XlibWindowHandle::new(1)), true),
            (
                RawWindowHandle::Xcb(XcbWindowHandle::new(NonZeroU32::MIN)),
                true,
            ),
            (
                RawWindowHandle::Wayland(WaylandWindowHandle::new(NonNull::dangling())),
                false,
            ),
            (
                RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::dangling())),
                false,
            ),
        ] {
            let hidden = Cell::new(false);
            hide_x11_popup(handle, || hidden.set(true));
            // This is the synchronous owner callback boundary, before a native
            // event loop can flush deferred window destruction on its own.
            assert_eq!(hidden.get(), expected);
        }
    }
}
