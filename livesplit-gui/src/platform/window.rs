//! Selected ordinary-window ownership, native modality and position operations.
//!
//! Backends own native policy; shared geometry owns centering and coordinate
//! fallback. These operations own no windows and do not enforce modal lifetimes.
//! Callers retain windows on their UI thread and preserve creation/visibility order.

pub(crate) use crate::platform::{
    window_alpha::preserve_window_alpha,
    window_backend::{
        WindowOwner, activates_on_show, apply_platform_window_attributes, native_owner_window,
        presenter_uses_transparency, sync_modal_window_states, window_surface_screen_position,
    },
    window_geometry::center_owned_window,
};
