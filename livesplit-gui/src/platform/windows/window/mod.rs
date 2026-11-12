//! Windows ordinary-window owners, attributes, native modality and coordinates.
//!
//! Owns native attribute/enablement operations and the client-position workaround,
//! not modal graph/focus workflows or presentation styles. Callers retain windows
//! on their UI thread and apply attributes before creation; native ownership does
//! not retain Rust owners.

use crate::platform::{backend::NativeWindow, windowing::NativeWindowOps};
use crate::platform::{
    window_geometry::fallback_surface_screen_position, windows::handle::window_hwnd,
};
use dpi::PhysicalPosition;
#[cfg(winit_backend)]
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};
// Ownership and taskbar policy reach winit as window attributes; the Win32
// backend applies the same policy while creating its windows.
#[cfg(winit_backend)]
use winit::{platform::windows::WindowAttributesWindows, window::WindowAttributes};

#[cfg(test)]
mod tests;

/// Native show already owns activation; preserve explicit focus for modals.
pub(crate) fn activates_on_show(_active: bool, modal: bool) -> bool {
    modal
}

/// Borrowed native owner for immediate window creation on this UI thread.
///
/// The private handle keeps raw HWNDs inside the backend. This token does not
/// retain the owner: callers must preserve its native lifetime through use and
/// apply the application's existing parent/child lifetime policy independently.
#[cfg(winit_backend)]
pub(crate) struct WindowOwner(HWND);

/// Select the existing Windows composition/layering path for transparent content.
pub(crate) fn presenter_uses_transparency(requested: bool) -> bool {
    // This presenter flag selects Windows composition/layering;
    // Wayland and X11 keep normal softbuffer surfaces with alpha intact.
    requested
}

#[cfg(winit_backend)]
pub(crate) fn native_owner_window(window: &NativeWindow) -> Option<WindowOwner> {
    window_hwnd(window).map(WindowOwner)
}

#[cfg(winit_backend)]
pub(crate) fn apply_platform_window_attributes(
    attributes: WindowAttributes,
    owner: Option<WindowOwner>,
    show_in_taskbar: bool,
) -> WindowAttributes {
    let mut platform_attributes = WindowAttributesWindows::default();

    if let Some(owner) = owner {
        platform_attributes = platform_attributes.with_owner_window(owner.0);
    }

    platform_attributes = platform_attributes.with_skip_taskbar(!show_in_taskbar);
    attributes.with_platform_attributes(Box::new(platform_attributes))
}

/// Synchronize native input enablement from the caller's surviving window registry.
///
/// Enumerates once and queries each key immediately before applying its enabled
/// state. Windows, their keys and modal graph stay borrowed on the UI thread;
/// iteration order and focus/removal sequencing belong to the caller.
pub(crate) fn sync_modal_window_states<'window, K, I>(
    windows: impl FnOnce() -> I,
    mut enabled: impl FnMut(K) -> bool,
) where
    I: IntoIterator<Item = (K, &'window NativeWindow)>,
{
    for (key, window) in windows() {
        // Native disabling keeps the owner from receiving accidental input while
        // a modal child dialog is open and matches normal desktop dialog behavior.
        window.set_input_enabled(enabled(key));
    }
}

pub(crate) fn window_surface_screen_position(window: &NativeWindow) -> PhysicalPosition<i32> {
    // Popup anchors are relative to the drawable surface, not the window frame.
    // Using the outer origin shifts menus and tooltips by the decoration size.
    // On Windows, ask the native client area directly to avoid depending on the
    // affected winit versions' conversion between client and window coordinates.
    // FIXME: https://github.com/rust-windowing/winit/issues/4566
    if let Some(hwnd) = window_hwnd(window) {
        let mut point = POINT { x: 0, y: 0 };

        // SAFETY: The caller retains this live window on its UI thread; hwnd is
        // its borrowed Win32 handle and point is writable for the call's duration.
        if unsafe { ClientToScreen(hwnd, &mut point) } != 0 {
            return PhysicalPosition::new(point.x, point.y);
        }
    }

    fallback_surface_screen_position(window)
}
