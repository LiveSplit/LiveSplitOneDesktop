//! Ordinary-window pixel-alpha capability from the active display protocol.
//!
//! This module only classifies the caller's existing display observation. It owns
//! no display, surface, pixels or window and does not choose Windows presentation
//! modes. Callers control when native attributes and presenters are created;
//! synthetic raw variants must never become borrowed handles or reach native APIs.

use winit::raw_window_handle::{HandleError, RawDisplayHandle};

#[cfg(test)]
mod tests;

/// Preserve alpha only when requested and supported by the observed protocol.
///
/// Does not observe the display for an opaque request; otherwise queries once.
/// Missing or unsupported observations fall back to opaque.
pub(crate) fn preserve_window_alpha(
    requested: bool,
    display: impl FnOnce() -> Result<RawDisplayHandle, HandleError>,
) -> bool {
    // Native alpha needs both an alpha-capable window and preserved
    // premultiplied pixels. Wayland uses its transparency hint (no opaque
    // region); X11 must request a depth-32 visual at window creation. AppKit
    // needs a nonopaque NSWindow with a clear background; the softbuffer fork
    // then selects premultiplied CoreGraphics images for that native window.
    // The software presenter then queries the actual buffer format so
    // X11's fallback to a depth-24 visual still uses the XRGB contract.
    // Windows retains its separate composition/layered-window path.
    requested
        && display().is_ok_and(|handle| {
            matches!(
                handle,
                RawDisplayHandle::Wayland(_)
                    | RawDisplayHandle::Xlib(_)
                    | RawDisplayHandle::Xcb(_)
                    | RawDisplayHandle::AppKit(_)
            )
        })
}
