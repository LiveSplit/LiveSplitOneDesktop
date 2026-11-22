//! AppKit child-panel parenting and closure with the shared software presenter.
//!
//! Popups stay attached to their native owner without making editors child
//! windows. Creation selects a non-activating panel; editing popups explicitly
//! become key, while completion lists retain the owner's native IME client. Callers
//! retain the entire native ancestry on the UI thread until child presentation
//! resources and windows are released.

use crate::{
    WindowTheme, diagnostics,
    platform::{
        backend::NativeWindow,
        os::{macos::backdrop, portable::popup},
        windowing::{NativeWindowOps, win32::WindowHandle as PopupHandle},
    },
};
use objc2_app_kit::{NSPanel, NSView};
use winit::{
    platform::macos::WindowExtMacOS,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::WindowAttributes,
};

pub(crate) use crate::platform::os::portable::popup::{
    popup_border_enabled, popup_initially_visible, popup_panel_radius, popup_shadow_enabled,
    popup_window_handle,
};

/// Popups already present with their pixel alpha preserved, which is all the
/// material needs to show through.
pub(crate) fn popup_material_needs_transparency() -> bool {
    false
}

/// Give the popup window the application's theme, which the material behind
/// its content follows. The popup runtime calls this when the popup opens and
/// again whenever the theme its rows paint with changes while it is open, so
/// the glass never shows the other theme's shade beneath them.
pub(crate) fn apply_popup_window_theme(window: &NativeWindow, theme: WindowTheme) {
    window.set_theme(Some(theme));
}

/// Install the native menu material before the presenter attaches its layer,
/// after giving the window the application's theme, returning whether it is
/// there. Every popup sits on it, as native AppKit menus do; content then
/// paints only its rows and controls. A failure is reported, and the content
/// paints its own panel instead.
pub(crate) fn apply_popup_window_appearance(
    window: &NativeWindow,
    radius: f32,
    theme: WindowTheme,
) -> bool {
    apply_popup_window_theme(window, theme);
    let result = window
        .window_handle()
        .map_err(|error| error.to_string())
        .and_then(|raw| match raw.as_raw() {
            // SAFETY: The popup was just created on this UI thread and is
            // borrowed for this call; winit owns the view and its NSPanel.
            // The backdrop is retained by AppKit's view hierarchy only.
            RawWindowHandle::AppKit(raw) => {
                backdrop::install(unsafe { raw.ns_view.cast::<NSView>().as_ref() }, radius)
                    .map(|()| true)
            }
            _ => Ok(false),
        });

    match result {
        Ok(installed) => installed,
        Err(error) => {
            diagnostics::report(format_args!(
                "Cannot install the native menu material: {error}"
            ));
            false
        }
    }
}

pub(crate) fn apply_platform_popup_attributes(
    attributes: WindowAttributes,
    _native_owner: Option<PopupHandle>,
    parent_window_handle: Option<RawWindowHandle>,
) -> WindowAttributes {
    if matches!(parent_window_handle, Some(RawWindowHandle::AppKit(_))) {
        // SAFETY: Runner retains the owning native ancestry before creating
        // this child and through its presenter/window release. The raw NSView
        // belongs to that live parent on this UI thread; AppKit/winit own the
        // child relationship and remove it during native window teardown.
        unsafe { attributes.with_parent_window(parent_window_handle) }
    } else {
        attributes
    }
}

pub(crate) fn show_popup_window(
    window: &NativeWindow,
    handle: Option<PopupHandle>,
    focusable: bool,
) {
    // Non-activating panels can still become key on a mouse press. A completion
    // list must keep the owner's IME client even while its scrollbar is used.
    // Ordinary text/editing popups retain their existing key-window behavior.
    match window.window_handle() {
        Ok(raw) => {
            if let RawWindowHandle::AppKit(raw) = raw.as_raw() {
                // SAFETY: Presentation runs on the UI thread with this borrowed
                // window alive. Its NSView and attached NSPanel remain owned by
                // winit throughout this call; no Objective-C reference escapes.
                let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };

                if let Some(native) = view.window()
                    && let Some(panel) = native.downcast_ref::<NSPanel>()
                {
                    // AppKit checks the actual hit view, which is WinitView,
                    // rather than the plain contentView wrapping it. A passive
                    // list opts out at that view while editable panels retain
                    // their keyboard requirement and explicit focus capability.
                    window.winit().set_needs_panel_to_become_key(focusable);
                    panel.setBecomesKeyOnlyIfNeeded(!focusable);
                }
            }
        }
        Err(error) => diagnostics::report(format_args!(
            "Cannot configure popup keyboard activation: {error}"
        )),
    }

    popup::show_popup_window(window, handle, focusable);

    if focusable {
        // Preserve native keyboard/IME focus for editable popups. Owner-routed
        // raw keys alone cannot start composition in a panel's text field: its
        // own NSView owns the native input-method session and cursor geometry.
        // Focus only after registration and presenter setup, never on creation
        // or later frames. Passive tooltips must keep their owner's key window.
        window.focus_window();
    }
}

pub(crate) fn hide_popup_window(window: &NativeWindow, _handle: Option<PopupHandle>) {
    // AppKit never used the X11 unmap barrier. Preserve native-handle diagnostics
    // while leaving visibility/destruction to the existing window teardown.
    popup::with_closing_popup_handle(window, |_| {});
}
