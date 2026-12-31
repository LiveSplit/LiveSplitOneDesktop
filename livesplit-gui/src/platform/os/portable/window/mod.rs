//! Portable ordinary-window attributes, owner behavior and coordinate fallback.
//!
//! Owner, taskbar and native-modal operations are no-ops; this module does not
//! emulate Windows ownership or change popup protocol rules. Callers retain windows
//! on the UI thread and
//! keep application modal/creation/visibility sequencing outside this backend.

use crate::platform::backend::NativeWindow;
#[cfg(not(target_os = "macos"))]
use crate::platform::{
    window::geometry::known_fallback_surface_screen_position,
    windowing::{MonitorBounds, NativeWindowOps},
};
#[cfg(not(target_os = "macos"))]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(not(target_os = "macos"))]
use winit::dpi::PhysicalPosition;
#[cfg(not(target_os = "macos"))]
use winit::window::WindowAttributes;

#[cfg(test)]
mod tests;

/// Portable targets supply no ordinary-window owner.
///
/// An uninhabited token keeps the common API typed without inventing native owner
/// support. Logical ownership/modal sequencing remains the caller's responsibility.
pub(crate) enum WindowOwner {}

/// Keep portable softbuffer surfaces on their normal alpha-preserving path.
pub(crate) fn presenter_uses_transparency(_requested: bool) -> bool {
    false
}

pub(crate) fn native_owner_window(_window: &NativeWindow) -> Option<WindowOwner> {
    None
}

/// Preserve the established explicit focus request only for modal windows.
/// Other activation remains with these backends' native show behavior.
#[cfg(not(target_os = "macos"))]
pub(crate) fn activates_on_show(_active: bool, modal: bool) -> bool {
    modal
}

/// Honor caller-selected chrome, including truly borderless AppKit timer windows.
/// Native resizing belongs to winit rather than an implicit title-bar override.
#[cfg(not(target_os = "macos"))]
pub(crate) fn apply_platform_window_attributes(
    attributes: WindowAttributes,
    _owner: Option<WindowOwner>,
    _show_in_taskbar: bool,
    _supports_fullscreen_modes: bool,
) -> WindowAttributes {
    attributes
}

/// Preserve the absence of native modal enablement on portable targets.
///
/// Neither callback is invoked: the old Windows-only loop also skipped registry
/// iteration and modal graph lookup here. Callers supply both lazily so a no-op
/// backend never adds per-window graph work or native observations.
pub(crate) fn sync_modal_window_states<'window, K, I>(
    _windows: impl FnOnce() -> I,
    _enabled: impl FnMut(K) -> bool,
) where
    I: IntoIterator<Item = (K, &'window NativeWindow)>,
{
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn window_surface_screen_position(window: &NativeWindow) -> PhysicalPosition<i32> {
    window_known_surface_screen_position(window).unwrap_or_else(|| window.surface_position())
}

/// Portable window managers expose monitor bounds here; their compositor's
/// popup constraint path performs any finer work-area placement.
#[cfg(not(target_os = "macos"))]
pub(crate) fn window_popup_area(window: &NativeWindow) -> MonitorBounds {
    window.monitor_bounds()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn window_known_surface_screen_position(
    window: &NativeWindow,
) -> Option<PhysicalPosition<i32>> {
    // An xdg_popup position is relative to its parent, even though winit
    // exposes it through outer_position. Wayland has no desktop coordinates.
    if matches!(
        window.window_handle().ok()?.as_raw(),
        RawWindowHandle::Wayland(_)
    ) {
        return None;
    }
    known_fallback_surface_screen_position(window)
}
