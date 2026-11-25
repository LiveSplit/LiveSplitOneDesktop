//! Native X11 override-redirect and EWMH popup role attributes.
//!
//! Callers supply content-independent roles and desktop-positioned attributes.
//! This backend owns no window or focus and never attaches a native parent;
//! raw handles are classified by variant, not dereferenced or lifetime-validated.

use crate::platform::window::popup::role::{PopupRole, x11_popup_role};
use winit::{
    platform::x11::{WindowAttributesX11, WindowType as X11WindowType},
    raw_window_handle::RawWindowHandle,
    window::WindowAttributes,
};

pub(crate) fn apply(
    attributes: WindowAttributes,
    role: impl FnOnce() -> PopupRole,
    parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    if let Some(role) = x11_popup_role(role, parent_window_handle) {
        // Winit explicitly rejects the portable WindowType::Popup on X11.
        // Its supported X11 attributes provide the native equivalent for
        // our desktop-positioned fallback: an override-redirect window is
        // mapped without the WM treating it as an independent application
        // window (taskbar, Alt-Tab, tiling, or automatic focus activation).
        // Set the EWMH type as well so the compositor recognizes its role.
        // Runner already routes keyboard/IME input from the focused owner
        // and handles owner blur. The X11 input adapter covers desktop presses
        // that leave keyboard focus unchanged, without stealing those clicks.
        // Winit's native role fields are private. Keep this translation and
        // the override-redirect literal source-reviewed alongside the pure
        // decision tests; those tests do not inspect native X11 output.
        let window_type = match role {
            PopupRole::PopupMenu => X11WindowType::PopupMenu,
            PopupRole::Combo => X11WindowType::Combo,
            PopupRole::Tooltip => X11WindowType::Tooltip,
        };

        attributes.with_platform_attributes(Box::new(
            WindowAttributesX11::default()
                .with_override_redirect(true)
                .with_x11_window_type(vec![window_type]),
        ))
    } else {
        attributes
    }
}
