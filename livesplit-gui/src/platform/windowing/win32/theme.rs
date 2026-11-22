//! The light or dark variant of the backend's window chrome.
//!
//! This module reads the system's app theme preference and applies a theme to
//! one window's title bar and border through DWM. It deliberately does not
//! decide which theme a window wants (the window's state does) or theme any
//! content, which the GUI paints itself.

use crate::{WindowTheme, diagnostics};
use std::{io, mem, ptr};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND},
        Graphics::Dwm::{
            DWMSBT_AUTO, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DwmSetWindowAttribute,
        },
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Input::KeyboardAndMouse::GetActiveWindow,
            WindowsAndMessaging::{
                DefWindowProcW, SPI_GETHIGHCONTRAST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, SystemParametersInfoW, WM_NCACTIVATE,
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

/// Draw `hwnd`'s title bar and border in `theme`. `refresh` repaints the
/// title bar of a window that is already showing. New windows paint their
/// requested theme when they are first shown.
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
        // Windows 11 can recolor the caption text while leaving its composed
        // background in the old theme, even after a non-client repaint. Let
        // DWM recreate its automatic caption backdrop in the new theme. These
        // decorated windows use the default backdrop in both modes.
        let set_backdrop = |backdrop: i32| {
            // SAFETY: The window is live and the input is a DWM_SYSTEMBACKDROP_TYPE.
            unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE as u32,
                    (&backdrop as *const i32).cast(),
                    size_of::<i32>() as u32,
                )
            }
        };

        if set_backdrop(DWMSBT_NONE) >= 0 {
            let result = set_backdrop(DWMSBT_AUTO);
            if result < 0 {
                diagnostics::report(format_args!(
                    "[window] Cannot restore the caption backdrop: HRESULT {result:#x}"
                ));
            }

            // Recalculate the non-client frame as well. An inactive caption
            // can otherwise retain the solid fallback instead of its material.
            // SAFETY: Recomputes only the frame of this live window.
            if unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
                )
            } == 0
            {
                diagnostics::report(format_args!(
                    "[window] Cannot refresh the caption: {}",
                    io::Error::last_os_error()
                ));
            }
        } else {
            // Earlier Windows versions have no system backdrop. Repaint the
            // legacy non-client frame in its actual activation state.
            // SAFETY: Default processing only repaints this thread's live HWND.
            unsafe {
                let active = GetActiveWindow() == hwnd;
                DefWindowProcW(hwnd, WM_NCACTIVATE, usize::from(!active), 0);
                DefWindowProcW(hwnd, WM_NCACTIVATE, usize::from(active), 0);
            }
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
