//! Windows wheel glide policy, from the system's wheel settings.
//!
//! Winit reports a wheel notch as the system's lines (vertical) or characters
//! (horizontal) per notch. A whole number of notches glides; fractions come
//! from precision touchpads and high resolution wheels and scroll at once.
//! The settings are read per wheel event, as winit itself does, so a changed
//! setting applies to the next notch without a cache to invalidate.

use crate::{
    diagnostics,
    platform::input::wheel::{line_delta, whole_notches},
};
use std::io;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
};
use winit::event::MouseScrollDelta;

/// Whole wheel notches glide (see `scroll::Glide`).
pub(crate) const GLIDES: bool = true;

/// Logical pixels per wheel line: Chrome's Windows value, so one notch at the
/// default three lines moves 100 pixels like a browser page does. Chromium
/// converts Windows wheel lines with `kScrollbarPixelsPerLine = 100 / 3` in
/// ui/events/blink/web_input_event_builders_win.cc.
pub(crate) const LINE_DISTANCE: f32 = 100.0 / 3.0;

/// The lines setting for "one screen at a time": UINT_MAX, as documented for
/// `SPI_GETWHEELSCROLLLINES`. `windows-sys` does not export it.
/// https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow
const WHEEL_PAGESCROLL: u32 = u32::MAX;

/// Winit's fallback when a setting cannot be read, or when lines are set to
/// "one screen at a time" (`WHEEL_PAGESCROLL`), which it does not support yet.
const WINIT_DEFAULT_PER_NOTCH: f32 = 3.0;

pub(crate) fn glides(delta: &MouseScrollDelta) -> bool {
    let Some((x, y)) = line_delta(delta) else {
        return false;
    };
    if y != 0.0 {
        whole_notches(y, per_notch(SPI_GETWHEELSCROLLLINES))
    } else {
        whole_notches(x, per_notch(SPI_GETWHEELSCROLLCHARS))
    }
}

/// The lines or characters winit multiplied one notch by, for `action`.
fn per_notch(action: u32) -> f32 {
    let mut value: u32 = 0;
    // SAFETY: Both read-only actions write exactly one UINT into live storage.
    // They neither change system settings nor retain the supplied pointer.
    let success = unsafe { SystemParametersInfoW(action, 0, (&raw mut value).cast(), 0) };
    if success == 0 {
        diagnostics::report(format_args!(
            "Cannot read the Windows wheel scroll setting: {}",
            io::Error::last_os_error()
        ));
        return WINIT_DEFAULT_PER_NOTCH;
    }
    if value == WHEEL_PAGESCROLL {
        WINIT_DEFAULT_PER_NOTCH
    } else {
        value as f32
    }
}
