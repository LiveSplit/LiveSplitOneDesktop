//! Windows popup chrome, native attributes and visibility operations.
//!
//! The window and runner layers decide when these operations run. Native handles
//! must remain valid on the UI thread. Parent retention remains unresolved when
//! bulk teardown releases ordinary-window storage before popup storage. This
//! backend does not establish that lifetime safety. Content, placement and focus
//! policy remain with callers; this backend owns no windows or popup hierarchy.

use crate::platform::backend::NativeWindow;
use crate::{
    WindowTheme, diagnostics,
    platform::{
        win32::{WindowHandle as PopupHandle, borrowed_window_handle},
        windows::acrylic,
    },
};
use std::{mem, ptr};
use windows_sys::Win32::{
    Graphics::Dwm::DwmSetWindowAttribute,
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW,
        SetWindowPos, ShowWindow, WS_BORDER, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE,
        WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SIZEBOX,
        WS_SYSMENU,
    },
};
// Only the winit backend builds popups from attributes.
#[cfg(winit_backend)]
use winit::{
    platform::windows::WindowAttributesWindows, raw_window_handle::RawWindowHandle,
    window::WindowAttributes,
};

/// Finish native styles before the runner explicitly shows the popup. Only
/// winit's popup attributes ask; the Win32 backend always creates hidden.
#[cfg(winit_backend)]
pub(crate) fn popup_initially_visible() -> bool {
    false
}

pub(crate) fn popup_panel_radius(_radius: f32) -> f32 {
    0.0
}

pub(crate) fn popup_border_enabled(_focusable: bool) -> bool {
    false
}

pub(crate) fn popup_shadow_enabled(focusable: bool) -> bool {
    !focusable
}

/// Acrylic only shows through transparent pixels, so popups with it present a
/// transparent surface.
pub(crate) fn popup_material_needs_transparency() -> bool {
    true
}

/// Retint the acrylic behind a popup that has it for `theme`.
pub(crate) fn apply_popup_window_theme(window: &NativeWindow, theme: WindowTheme) {
    if let Some(handle) = popup_window_handle(window)
        && !acrylic::install(handle, theme)
    {
        diagnostics::report(format_args!(
            "[popup] Cannot retint the acrylic behind a popup for the {theme:?} theme"
        ));
    }
}

#[cfg(winit_backend)]
pub(crate) fn apply_platform_popup_attributes(
    attributes: WindowAttributes,
    native_owner: Option<PopupHandle>,
    parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    let attributes = if matches!(parent_window_handle, Some(RawWindowHandle::Win32(_))) {
        // SAFETY: The UI-thread runner acquires an owning parent/ancestry guard
        // before creation and retains it until the child's presenter and window
        // references have released, including construction failure and bulk Drop.
        unsafe { attributes.with_parent_window(parent_window_handle) }
    } else {
        attributes
    };

    let mut platform_attributes = WindowAttributesWindows::default().with_skip_taskbar(true);

    if let Some(native_owner) = native_owner {
        platform_attributes = platform_attributes.with_owner_window(native_owner.as_raw() as _);
    }

    platform_attributes = platform_attributes.with_undecorated_shadow(false);
    attributes.with_platform_attributes(Box::new(platform_attributes))
}

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;

const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;

const DWM_WINDOW_CORNER_PREFERENCE_ROUND: u32 = 2;

const DWM_WINDOW_CORNER_PREFERENCE_ROUNDSMALL: u32 = 3;

/// Round the popup and put acrylic behind it where the system draws it,
/// returning whether the material is there. DWM then also draws the popup's
/// border and shadow around the rounded window, as for the system's menus.
pub(crate) fn apply_popup_window_appearance(
    window: &NativeWindow,
    radius: f32,
    theme: WindowTheme,
) -> bool {
    let Some(handle) = popup_window_handle(window) else {
        return false;
    };

    let corner_preference = if radius <= 12.0 {
        DWM_WINDOW_CORNER_PREFERENCE_ROUNDSMALL
    } else {
        DWM_WINDOW_CORNER_PREFERENCE_ROUND
    };

    // SAFETY: The borrowed live HWND belongs to this UI thread. Both attribute
    // buffers remain alive and have their exact byte sizes for these calls.
    unsafe {
        // Corner preference is optional and unsupported before Windows 11.
        let _ = DwmSetWindowAttribute(
            handle.as_raw() as _,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_preference as *const _ as _,
            mem::size_of_val(&corner_preference) as u32,
        );

        let transitions_disabled: i32 = 1;

        // DWM animation preference is cosmetic; unavailable DWM must not block popups.
        let _ = DwmSetWindowAttribute(
            handle.as_raw() as _,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &transitions_disabled as *const _ as _,
            mem::size_of_val(&transitions_disabled) as u32,
        );
    }

    sanitize_popup_window_style(handle.as_raw());
    if !acrylic::available() {
        return false;
    }

    // Content paints its own panel without the material, so a failure only
    // costs the glass; report it for diagnosis.
    let installed = acrylic::install(handle, theme);
    if !installed {
        diagnostics::report(format_args!("[popup] Cannot put acrylic behind a popup"));
    }
    installed
}

pub(crate) fn popup_window_handle(window: &NativeWindow) -> Option<PopupHandle> {
    borrowed_window_handle(window)
}

pub(crate) fn show_popup_window(
    _window: &NativeWindow,
    handle: Option<PopupHandle>,
    focusable: bool,
) {
    let Some(handle) = handle else {
        return;
    };

    // SAFETY: The caller retains this live popup HWND on its owning UI thread.
    unsafe {
        let command = if focusable {
            SW_SHOW
        } else {
            SW_SHOWNOACTIVATE
        };

        // ShowWindow returns previous visibility, not an operation success flag.
        let _ = ShowWindow(handle.as_raw() as _, command);
    }
}

fn sanitize_popup_window_style(hwnd: isize) {
    unsafe {
        let style = GetWindowLongW(hwnd as _, GWL_STYLE) as u32;
        let style = (style | WS_POPUP)
            & !(WS_CAPTION | WS_BORDER | WS_SIZEBOX | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX);
        SetWindowLongW(hwnd as _, GWL_STYLE, style as i32);

        let ex_style = GetWindowLongW(hwnd as _, GWL_EXSTYLE) as u32;
        let ex_style = (ex_style | WS_EX_TOOLWINDOW)
            & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE);
        SetWindowLongW(hwnd as _, GWL_EXSTYLE, ex_style as i32);

        SetWindowPos(
            hwnd as _,
            ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOACTIVATE,
        );
    }
}

pub(crate) fn hide_popup_window(_window: &NativeWindow, handle: Option<PopupHandle>) {
    let Some(handle) = handle else {
        return;
    };

    // SAFETY: The caller retains this live popup HWND on its owning UI thread.
    unsafe {
        // ShowWindow returns previous visibility, not an operation success flag.
        let _ = ShowWindow(handle.as_raw() as _, SW_HIDE);
    }
}
