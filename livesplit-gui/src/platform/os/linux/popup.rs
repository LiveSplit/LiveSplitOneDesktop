//! Linux popup parenting and pre-chooser visibility barriers.
//!
//! Wayland parenting requires the caller to retain the owning native ancestry.
//! X11 popup closure unmaps before synchronous chooser callbacks; drawing and ordinary
//! popup chrome stay shared. This backend owns no popup content or native window.

use crate::{
    WindowTheme,
    platform::{
        backend::NativeWindow,
        os::portable::popup,
        windowing::{NativeWindowOps, win32::WindowHandle as PopupHandle},
    },
};
use winit::{raw_window_handle::RawWindowHandle, window::WindowAttributes};

pub(crate) use crate::platform::os::portable::popup::{
    popup_border_enabled, popup_initially_visible, popup_panel_radius, popup_shadow_enabled,
    popup_window_handle, show_popup_window,
};

/// No material is ever installed, so this never applies.
pub(crate) fn popup_material_needs_transparency() -> bool {
    false
}

/// Neither X11 nor Wayland offers a portable menu material behind a client
/// surface (blur is compositor-specific), so every popup paints its panel.
pub(crate) fn apply_popup_window_appearance(
    _window: &NativeWindow,
    _radius: f32,
    _theme: WindowTheme,
) -> bool {
    false
}

/// Popups paint their whole panel, so no native surface follows the theme.
pub(crate) fn apply_popup_window_theme(_window: &NativeWindow, _theme: WindowTheme) {}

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

pub(crate) fn hide_popup_window(window: &NativeWindow, _handle: Option<PopupHandle>) {
    popup::with_closing_popup_handle(window, |handle| {
        hide_x11_popup(handle, || window.set_visible(false));
    });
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
    use super::*;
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
