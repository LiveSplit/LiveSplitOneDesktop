//! Windows ordinary-window owners, attributes, native modality and coordinates.
//!
//! Owns native attribute/enablement operations and the client-position workaround,
//! not modal graph/focus workflows or presentation styles. Callers retain windows
//! on their UI thread and apply attributes before creation; native ownership does
//! not retain Rust owners.

use crate::platform::{
    backend::NativeWindow,
    os::windows::handle::window_hwnd,
    window::geometry::{fallback_surface_screen_position, known_fallback_surface_screen_position},
    windowing::NativeWindowOps,
};
use dpi::PhysicalPosition;
use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};

#[cfg(test)]
mod tests;

/// Native show already owns activation; preserve explicit focus for modals.
pub(crate) fn activates_on_show(_active: bool, modal: bool) -> bool {
    modal
}

/// Select the existing Windows composition/layering path for transparent content.
pub(crate) fn presenter_uses_transparency(requested: bool) -> bool {
    // This presenter flag selects Windows composition/layering;
    // Wayland and X11 keep normal softbuffer surfaces with alpha intact.
    requested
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
    window_known_surface_screen_position(window)
        .unwrap_or_else(|| fallback_surface_screen_position(window))
}

pub(crate) fn window_known_surface_screen_position(
    window: &NativeWindow,
) -> Option<PhysicalPosition<i32>> {
    // Popup anchors are relative to the drawable surface, not the window frame.
    // Using the outer origin shifts menus and tooltips by the decoration size,
    // so ask Windows where the client area's origin is on screen.
    if let Some(hwnd) = window_hwnd(window) {
        let mut point = POINT { x: 0, y: 0 };

        // SAFETY: The caller retains this live window on its UI thread; hwnd is
        // its borrowed Win32 handle and point is writable for the call's duration.
        if unsafe { ClientToScreen(hwnd, &mut point) } != 0 {
            return Some(PhysicalPosition::new(point.x, point.y));
        }
    }

    known_fallback_surface_screen_position(window)
}
