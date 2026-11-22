//! Read Windows contrast enablement and user-selected system color pairs.
//!
//! This backend owns the native query, but does not take ownership of its scheme
//! pointer. It never changes settings, retains native pointers or selects an
//! application theme. Call only at notification/focus/resume boundaries.

use crate::{
    appearance::theme::{Contrast, ContrastColors},
    diagnostics,
    graphics::Color,
};
use std::{io, mem::size_of};
use windows_sys::Win32::{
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
    // action retains no pointer. The returned scheme pointer is neither read nor
    // retained: only the flags and the independently queried colors are needed.
    let success = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            native.cbSize,
            (&mut native as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };

    // Windows 11 (build 26100.9711) returns the same cached scheme pointer on
    // successive GETs. Despite HIGHCONTRASTW's documentation saying LocalFree,
    // freeing it corrupts native storage and a later focus refresh double-frees
    // it. Leave it with Windows, as WinForms does when reading HighContrast.
    // Revisit only if Windows provides a different explicit ownership contract.
    // https://github.com/dotnet/winforms/blob/main/src/System.Windows.Forms/System/Windows/Forms/SystemInformation.cs
    if success == 0 {
        diagnostics::report(format_args!(
            "Cannot read Windows contrast preference: {}",
            io::Error::last_os_error()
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
    // COLORREF packs red in the low byte, unlike the graphics ARGB color value.
    let [red, green, blue, _] = colorref.to_le_bytes();
    Color::from_rgb(red, green, blue)
}

#[cfg(test)]
mod tests {
    use crate::platform::os::windows::preferences::{self, contrast::*};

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
    #[ignore = "reads the host Windows contrast settings; no windows or setting changes"]
    fn native_contrast_can_be_refreshed_repeatedly() {
        // A single read misses ownership errors in the returned scheme pointer.
        // Reproduce the repeated queries made by focus and preference changes in
        // one process, so incorrectly releasing cached native storage is caught.
        for _ in 0..64 {
            assert!(read().is_some(), "Windows supplies contrast settings");
        }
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
