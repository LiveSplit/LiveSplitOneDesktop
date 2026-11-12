//! The light or dark variant of the backend's window chrome.
//!
//! This module reads the system's app theme preference and applies a theme to
//! one window's title bar and border through DWM. It deliberately does not
//! decide which theme a window wants (the window's state does) or theme any
//! content, which the GUI paints itself.

use crate::WindowTheme;
use std::{mem, ptr};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND},
        Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Input::KeyboardAndMouse::GetActiveWindow,
            WindowsAndMessaging::{
                DefWindowProcW, SPI_GETHIGHCONTRAST, SystemParametersInfoW, WM_NCACTIVATE,
            },
        },
    },
    core::BOOL,
    w,
};

/// The setting Windows' "Choose your app mode" writes. The value is a DWORD
/// that is zero for dark apps and non-zero for light ones.
const PERSONALIZE_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";

/// The system's preferred chrome theme, or None if the system has no app
/// theme preference (before Windows 10 version 1809).
///
/// High contrast themes always report light, as winit's Windows backend does:
/// DWM ignores the dark-mode attribute there, and content then follows the
/// high contrast colors rather than a dark palette.
pub(crate) fn system_theme() -> Option<WindowTheme> {
    if high_contrast() {
        return Some(WindowTheme::Light);
    }

    apps_use_light_theme().map(|light| {
        if light {
            WindowTheme::Light
        } else {
            WindowTheme::Dark
        }
    })
}

/// Whether the system's message `WM_SETTINGCHANGE` carrying `area` may have
/// changed the app theme preference. Windows names the changed area in the
/// message; the theme preference reports itself as `ImmersiveColorSet`.
pub(crate) fn is_theme_setting(area: &[u16]) -> bool {
    area.iter().copied().eq("ImmersiveColorSet".encode_utf16())
}

/// Draw `hwnd`'s title bar and border in `theme`. `refresh` repaints the
/// title bar of a window that is already showing, which Windows 10 does not
/// do by itself after the attribute changes; new windows paint correctly when
/// they are first shown.
pub(crate) fn apply(hwnd: HWND, theme: WindowTheme, refresh: bool) {
    let dark = BOOL::from(theme == WindowTheme::Dark);

    // SAFETY: `hwnd` is a live window of this thread, and the attribute
    // buffer is alive and exactly as large as passed. The attribute is
    // documented since Windows 11 and Windows 10 version 2004; earlier
    // systems reject it and keep a light title bar, which is cosmetic, so the
    // result is not reported.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const BOOL).cast(),
            mem::size_of::<BOOL>() as u32,
        );
    }

    if refresh {
        // Deactivating and reactivating the non-client area repaints the
        // title bar in its current activation state. This is the same
        // workaround winit's Windows backend uses.
        // SAFETY: Default processing of WM_NCACTIVATE only repaints the
        // frame of this thread's live window.
        unsafe {
            let active = GetActiveWindow() == hwnd;
            DefWindowProcW(hwnd, WM_NCACTIVATE, usize::from(!active), 0);
            DefWindowProcW(hwnd, WM_NCACTIVATE, usize::from(active), 0);
        }
    }
}

fn apps_use_light_theme() -> Option<bool> {
    let key: Vec<u16> = PERSONALIZE_KEY.encode_utf16().chain([0]).collect();
    let mut value = 0u32;
    let mut size = mem::size_of::<u32>() as u32;

    // SAFETY: The key and value names are NUL-terminated wide strings, and
    // `value` is a writable DWORD whose size is passed in `size`; the type
    // restriction guarantees nothing larger is written.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };

    (status == ERROR_SUCCESS).then_some(value != 0)
}

fn high_contrast() -> bool {
    let mut settings = HIGHCONTRASTW {
        cbSize: mem::size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: ptr::null_mut(),
    };

    // SAFETY: SPI_GETHIGHCONTRAST fills the HIGHCONTRASTW whose size it is
    // given; the scheme name pointer it may return is not used.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            settings.cbSize,
            (&mut settings as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };

    read != 0 && settings.dwFlags & HCF_HIGHCONTRASTON != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_immersive_color_set_area_changes_the_theme() {
        let area = |text: &str| text.encode_utf16().collect::<Vec<_>>();

        assert!(is_theme_setting(&area("ImmersiveColorSet")));
        assert!(!is_theme_setting(&area("ImmersiveColorSetX")));
        assert!(!is_theme_setting(&area("WindowMetrics")));
        assert!(!is_theme_setting(&[]));
    }
}
