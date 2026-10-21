//! Read Windows contrast enablement and user-selected system color pairs.
//!
//! This backend owns the native query and returned scheme-buffer lifetime. It
//! never changes settings, retains native pointers or selects an application
//! theme. Call only at the runtime's notification/focus/resume boundaries.

use crate::{
    diagnostics,
    theme::{Contrast, ContrastColors},
};
use skia_safe::Color;
use std::{io, mem::size_of};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Graphics::Gdi::{
        COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT,
        COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    },
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
    },
};

pub(crate) fn read() -> Option<Contrast> {
    let mut native = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: the size matches live writable HIGHCONTRASTW storage. This GET
    // action retains no pointer. Its optional allocated scheme name is freed
    // below on both success and failure, without being read or stored.
    let success = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            native.cbSize,
            (&mut native as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };
    let error = (success == 0).then(io::Error::last_os_error);

    if !native.lpszDefaultScheme.is_null() {
        // SAFETY: the API documents a system-allocated buffer released with
        // LocalFree. This is its sole release; no consumer retains the pointer.
        // https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-highcontrastw
        let failed = unsafe { LocalFree(native.lpszDefaultScheme.cast()) };
        if !failed.is_null() {
            diagnostics::report(format_args!(
                "Cannot release Windows contrast scheme buffer: {}",
                io::Error::last_os_error()
            ));
        }
    }

    if let Some(error) = error {
        diagnostics::report(format_args!(
            "Cannot read Windows contrast preference: {error}"
        ));
        return None;
    }

    Some(decode(native.dwFlags, || {
        // SAFETY: these documented system-color indices require no pointer or
        // native handle. Zero is valid black, not a failed color observation.
        unsafe {
            ContrastColors {
                canvas: color(GetSysColor(COLOR_WINDOW)),
                text: color(GetSysColor(COLOR_WINDOWTEXT)),
                button: color(GetSysColor(COLOR_BTNFACE)),
                button_text: color(GetSysColor(COLOR_BTNTEXT)),
                highlight: color(GetSysColor(COLOR_HIGHLIGHT)),
                highlight_text: color(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                disabled_text: color(GetSysColor(COLOR_GRAYTEXT)),
                link: color(GetSysColor(COLOR_HOTLIGHT)),
            }
        }
    }))
}

fn decode(flags: u32, read_colors: impl FnOnce() -> ContrastColors) -> Contrast {
    if flags & HCF_HIGHCONTRASTON == 0 {
        Contrast::Standard
    } else {
        Contrast::Forced(read_colors())
    }
}

fn color(colorref: u32) -> Color {
    // COLORREF packs red in the low byte, unlike Skia's ARGB color value.
    let [red, green, blue, _] = colorref.to_le_bytes();
    Color::from_rgb(red, green, blue)
}

#[cfg(test)]
mod tests {
    use crate::platform::windows::preferences::{self, contrast::*};

    #[test]
    fn disabled_contrast_does_not_read_the_palette_and_black_is_valid() {
        assert_eq!(
            decode(0, || panic!("ordinary themes need no forced palette")),
            Contrast::Standard
        );
        assert_eq!(color(0), Color::BLACK);
        assert_eq!(color(0x00563412), Color::from_rgb(0x12, 0x34, 0x56));
    }

    #[test]
    #[ignore = "reads the host Windows accessibility settings; no windows or setting changes"]
    fn native_accessibility_preferences_are_readable() {
        let contrast = read().expect("Windows supplies contrast settings");
        let motion =
            preferences::motion().expect("Windows supplies client-area animation settings");
        let width = preferences::caret_width().expect("Windows supplies a positive caret width");
        eprintln!("contrast={contrast:?}, motion={motion:?}, caret_width={width:?}");
    }
}
