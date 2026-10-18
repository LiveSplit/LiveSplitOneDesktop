//! Selected native popup attributes, chrome and visibility operations.
//!
//! Backends choose native placement and initial-focus policy without owning
//! content, windows or hierarchy transitions. Callers retain UI-thread native
//! handles and preserve creation/show/hide order. Native parent lifetime safety
//! during bulk teardown remains unresolved.

pub(crate) use super::popup_backend::{
    apply_platform_popup_attributes, apply_popup_window_appearance, hide_popup_window,
    popup_border_enabled, popup_panel_radius, popup_shadow_enabled, popup_window_handle,
    show_popup_window,
};
pub(crate) use super::popup_definition::{
    clears_owner_blur_suppression, popup_definition_attributes,
};
pub(crate) use super::popup_role::PopupRole;
#[cfg(test)]
pub(crate) use super::popup_role::x11_popup_role;

// Keep the always-observed request path distinct from the backend-selected one:
// menus and opened popups historically skip handle queries on portable targets.
pub(crate) use super::win32::{WindowHandle as PopupHandle, borrowed_window_handle as popup_owner};
