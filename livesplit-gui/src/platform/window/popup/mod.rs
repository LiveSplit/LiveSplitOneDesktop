//! Selected native popup attributes, chrome and visibility operations.
//!
//! Backends choose native placement and initial-focus policy without owning
//! content, windows or hierarchy transitions. Callers retain UI-thread native
//! handles and preserve creation/show/hide order. Native parent lifetime safety
//! during bulk teardown remains unresolved.

mod definition;
pub(crate) mod placement;
mod role;
#[cfg(any(test, feature = "test-support"))]
mod test_support;

/// Win32 leaves keyboard focus on the ordinary HWND even for editable popups.
/// Its input context and accessibility focus follow the logical keyboard target.
pub(crate) const OWNER_HOSTS_POPUP_INPUT: bool = cfg!(win32_backend);

pub(crate) use crate::platform::popup_backend::{
    POPUP_CHROME, apply_popup_window_appearance, apply_popup_window_theme, hide_popup_window,
    popup_material_needs_transparency, popup_window_handle, show_popup_window,
};
pub(crate) use definition::clears_owner_blur_suppression;
pub(crate) use role::PopupRole;
#[cfg(test)]
pub(crate) use role::x11_popup_role;
// Only the winit backend builds popups from attributes.
#[cfg(winit_backend)]
pub(crate) use crate::platform::popup_backend::apply_platform_popup_attributes;
#[cfg(winit_backend)]
pub(crate) use definition::popup_definition_attributes;

// Keep the always-observed request path distinct from the backend-selected one:
// menus and opened popups historically skip handle queries on portable targets.
pub(crate) use crate::platform::windowing::win32::{
    WindowHandle as PopupHandle, borrowed_window_handle as popup_owner,
};
