//! Popup role passthrough for backends without native X11 role attributes.
//!
//! The caller owns placement and parent attachment. Preserve its attributes and
//! skip the role callback entirely; this operation observes/retains no window.

use crate::platform::window::popup::role::PopupRole;
use winit::{raw_window_handle::RawWindowHandle, window::WindowAttributes};

pub(crate) fn apply(
    attributes: WindowAttributes,
    _role: impl FnOnce() -> PopupRole,
    _parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    attributes
}
