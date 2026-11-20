//! Selected native popup attributes, chrome and visibility operations.
//!
//! Backends choose native placement and initial-focus policy without owning
//! content, windows or hierarchy transitions. Callers retain UI-thread native
//! handles and preserve creation/show/hide order. Native parent lifetime safety
//! during bulk teardown remains unresolved.

/// Win32 leaves keyboard focus on the ordinary HWND even for editable popups.
/// Its input context and accessibility focus follow the logical keyboard target.
pub(crate) const OWNER_HOSTS_POPUP_INPUT: bool = cfg!(win32_backend);

#[cfg(test)]
pub(crate) use crate::platform::popup_role::x11_popup_role;
pub(crate) use crate::platform::{
    popup_backend::{
        apply_popup_window_appearance, apply_popup_window_theme, hide_popup_window,
        popup_border_enabled, popup_material_needs_transparency, popup_panel_radius,
        popup_shadow_enabled, popup_window_handle, show_popup_window,
    },
    popup_definition::clears_owner_blur_suppression,
    popup_role::PopupRole,
};
// Only the winit backend builds popups from attributes; see `popup_definition`.
#[cfg(winit_backend)]
pub(crate) use crate::platform::{
    popup_backend::apply_platform_popup_attributes, popup_definition::popup_definition_attributes,
};

// Keep the always-observed request path distinct from the backend-selected one:
// menus and opened popups historically skip handle queries on portable targets.
pub(crate) use crate::platform::win32::{
    WindowHandle as PopupHandle, borrowed_window_handle as popup_owner,
};
