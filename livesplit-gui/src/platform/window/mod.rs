//! Selected ordinary-window ownership, native modality and position operations.
//!
//! Backends own native policy; shared geometry owns centering and coordinate
//! fallback. These operations own no windows and do not enforce modal lifetimes.
//! Callers retain windows on their UI thread and preserve creation/visibility order.

pub(crate) mod popup;

mod alpha;
pub(crate) mod geometry;

pub(crate) use crate::platform::window_backend::{
    activates_on_show, presenter_uses_transparency, sync_modal_window_states,
    window_known_surface_screen_position, window_surface_screen_position,
};
pub(crate) use alpha::preserve_window_alpha;
pub(crate) use geometry::center_owned_window;
// Ownership and taskbar policy as winit attributes; the Win32 backend applies
// the same policy itself while creating windows.
#[cfg(winit_backend)]
pub(crate) use crate::platform::window_backend::{
    apply_platform_window_attributes, native_owner_window, window_popup_area,
};
