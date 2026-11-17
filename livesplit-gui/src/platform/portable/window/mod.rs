//! Portable ordinary-window attributes, owner behavior and coordinate fallback.
//!
//! Owner, taskbar and native-modal operations are no-ops; this module does not
//! emulate Windows ownership or change popup protocol rules. Callers retain windows
//! on the UI thread and
//! keep application modal/creation/visibility sequencing outside this backend.

use crate::platform::{
    backend::NativeWindow,
    window_geometry::{fallback_surface_screen_position, known_fallback_surface_screen_position},
};
use winit::{dpi::PhysicalPosition, window::WindowAttributes};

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
pub(crate) fn apply_platform_window_attributes(
    attributes: WindowAttributes,
    _owner: Option<WindowOwner>,
    _show_in_taskbar: bool,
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

pub(crate) fn window_surface_screen_position(window: &NativeWindow) -> PhysicalPosition<i32> {
    fallback_surface_screen_position(window)
}

pub(crate) fn window_known_surface_screen_position(
    window: &NativeWindow,
) -> Option<PhysicalPosition<i32>> {
    known_fallback_surface_screen_position(window)
}
