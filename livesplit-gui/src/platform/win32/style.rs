//! The Win32 window styles of the backend's windows, derived from what the GUI
//! describes.
//!
//! This module only computes style bits; it touches no window, so the policy
//! is unit tested. Window creation applies the result (`window`), and the
//! window procedure implements the parts styles cannot express, such as
//! hiding an undecorated window's frame (`procedure`).

use crate::{
    WindowButtons, WindowDefinition, WindowLevel, platform::windowing::SurfaceRequirements,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION, WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SIZEBOX, WS_SYSMENU,
};

/// The style and extended style a window is created with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Styles {
    pub(crate) style: WINDOW_STYLE,
    pub(crate) ex_style: WINDOW_EX_STYLE,
}

/// How a window's frame is drawn, which the window procedure needs while
/// Windows sizes the non-client area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    /// Windows draws the title bar and border.
    Decorated,
    /// The window keeps a caption style but claims its whole area as client
    /// area, so content draws its own chrome (see [`window_styles`]).
    Undecorated,
    /// A popup: no frame styles at all.
    Popup,
}

/// The styles of an application window. `owned` is whether the window has an
/// owner window (dialogs).
///
/// Every application window keeps a caption and system menu, decorated or
/// not. Windows ties Aero Snap, minimizing from the taskbar and the system
/// menu (Alt+Space) to those styles, so removing them would lose that
/// behavior for undecorated windows. Undecorated windows hide the frame
/// instead by claiming the whole window as client area while Windows
/// calculates the frame (`WM_NCCALCSIZE`), which is also what winit does.
/// Presentation's software path (`platform::windows::present::styles`)
/// relies on that shape when it filters caption bits.
pub(crate) fn window_styles(
    definition: &WindowDefinition,
    owned: bool,
    surface: SurfaceRequirements,
) -> Styles {
    // WS_CAPTION includes WS_BORDER. WS_CLIPSIBLINGS keeps sibling windows
    // from drawing into each other, which Windows recommends for top-level
    // windows that may overlap.
    let mut style = WS_CAPTION | WS_SYSMENU | WS_CLIPSIBLINGS;

    if definition.resizable {
        style |= WS_SIZEBOX;
    }

    if definition.buttons.contains(WindowButtons::MINIMIZE) {
        style |= WS_MINIMIZEBOX;
    }

    if definition.buttons.contains(WindowButtons::MAXIMIZE) {
        style |= WS_MAXIMIZEBOX;
    }

    let mut ex_style = WS_EX_WINDOWEDGE;

    // Unowned windows appear in the taskbar and owned ones do not, unless
    // asked to. An unowned window that must stay out of the taskbar would need
    // a hidden owner or the taskbar's COM interface; the application only
    // keeps owned dialogs out of it, so neither is implemented.
    if owned && definition.show_in_taskbar {
        ex_style |= WS_EX_APPWINDOW;
    }

    if definition.window_level == WindowLevel::AlwaysOnTop {
        ex_style |= WS_EX_TOPMOST;
    }

    if surface.no_redirection_bitmap {
        ex_style |= WS_EX_NOREDIRECTIONBITMAP;
    }

    Styles { style, ex_style }
}

/// The frame an application window gets from `definition`.
pub(crate) fn window_frame(definition: &WindowDefinition) -> Frame {
    if definition.decorations {
        Frame::Decorated
    } else {
        Frame::Undecorated
    }
}

/// The styles of a popup window. Popups stay above ordinary windows, stay out
/// of the taskbar and Alt+Tab (tool windows), and only take activation when
/// they want keyboard focus, so opening a menu does not deactivate its owner.
pub(crate) fn popup_styles(wants_focus: bool, surface: SurfaceRequirements) -> Styles {
    let style = WS_POPUP | WS_CLIPSIBLINGS;
    let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;

    if !wants_focus {
        ex_style |= WS_EX_NOACTIVATE;
    }

    if surface.no_redirection_bitmap {
        ex_style |= WS_EX_NOREDIRECTIONBITMAP;
    }

    Styles { style, ex_style }
}

#[cfg(test)]
mod tests {
    use crate::{WindowKey, platform::win32::style::*};

    fn definition() -> WindowDefinition {
        WindowDefinition::new(WindowKey::new(1), "title")
    }

    #[test]
    fn ordinary_windows_keep_caption_styles_even_without_decorations() {
        let mut definition = definition();
        let decorated = window_styles(&definition, false, SurfaceRequirements::default());

        definition.decorations = false;
        let undecorated = window_styles(&definition, false, SurfaceRequirements::default());

        // The frame is hidden by the window procedure, not by the styles.
        assert_eq!(decorated, undecorated);
        assert_eq!(decorated.style & WS_CAPTION, WS_CAPTION);
        assert_eq!(decorated.style & WS_SYSMENU, WS_SYSMENU);
        assert_eq!(window_frame(&definition), Frame::Undecorated);
    }

    #[test]
    fn resizing_and_buttons_follow_the_definition() {
        let mut definition = definition();
        let styles = window_styles(&definition, false, SurfaceRequirements::default());
        assert_eq!(
            styles.style & (WS_SIZEBOX | WS_MINIMIZEBOX | WS_MAXIMIZEBOX),
            WS_SIZEBOX | WS_MINIMIZEBOX | WS_MAXIMIZEBOX
        );

        definition.resizable = false;
        definition.buttons = WindowButtons::CLOSE;
        let styles = window_styles(&definition, false, SurfaceRequirements::default());
        assert_eq!(
            styles.style & (WS_SIZEBOX | WS_MINIMIZEBOX | WS_MAXIMIZEBOX),
            0
        );
    }

    #[test]
    fn only_owned_windows_need_an_explicit_taskbar_button() {
        let mut definition = definition();
        let unowned = window_styles(&definition, false, SurfaceRequirements::default());
        let owned = window_styles(&definition, true, SurfaceRequirements::default());
        assert_eq!(unowned.ex_style & WS_EX_APPWINDOW, 0);
        assert_eq!(owned.ex_style & WS_EX_APPWINDOW, WS_EX_APPWINDOW);

        definition.show_in_taskbar = false;
        let owned = window_styles(&definition, true, SurfaceRequirements::default());
        assert_eq!(owned.ex_style & WS_EX_APPWINDOW, 0);
    }

    #[test]
    fn level_and_surface_requirements_set_extended_styles() {
        let mut definition = definition();
        definition.window_level = WindowLevel::AlwaysOnTop;
        let surface = SurfaceRequirements {
            no_redirection_bitmap: true,
        };
        let styles = window_styles(&definition, false, surface);
        assert_eq!(styles.ex_style & WS_EX_TOPMOST, WS_EX_TOPMOST);
        assert_eq!(
            styles.ex_style & WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_NOREDIRECTIONBITMAP
        );
    }

    #[test]
    fn popups_activate_only_when_they_want_focus() {
        let passive = popup_styles(false, SurfaceRequirements::default());
        let focusable = popup_styles(true, SurfaceRequirements::default());

        for styles in [passive, focusable] {
            assert_eq!(styles.style & WS_POPUP, WS_POPUP);
            assert_eq!(styles.style & WS_CAPTION, 0);
            assert_eq!(
                styles.ex_style & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST),
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST
            );
        }

        assert_eq!(passive.ex_style & WS_EX_NOACTIVATE, WS_EX_NOACTIVATE);
        assert_eq!(focusable.ex_style & WS_EX_NOACTIVATE, 0);
    }
}
