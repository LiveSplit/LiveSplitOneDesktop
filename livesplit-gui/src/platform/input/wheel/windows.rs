//! Windows wheel glide policy, from the system's wheel settings.
//!
//! Both Windows backends (the GUI's own and winit) report a wheel notch as the
//! system's lines (vertical) or characters (horizontal) per notch, read here.
//! A whole number of notches glides; fractions come from high resolution
//! wheels and scroll at once. With the GUI's own backend, precision touchpads
//! do not reach this policy: it hands their gestures to DirectManipulation
//! and reports them as touchpad pixel deltas that follow the fingers and the
//! system's fling, which never glide. Under winit they still arrive as the
//! system's accelerated wheel messages, judged here like any wheel. The settings are read per
//! wheel event, as winit itself does, so a changed setting applies to the next
//! notch without a cache to invalidate.

use crate::{
    diagnostics,
    input::MouseScrollDelta,
    platform::input::wheel::{line_delta, whole_notches},
};
use std::io;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
};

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
/// The GUI's own backend uses the same value, so both scroll alike.
const WINIT_DEFAULT_PER_NOTCH: f32 = 3.0;

pub(crate) fn glides(delta: &MouseScrollDelta) -> bool {
    let Some((x, y)) = line_delta(delta) else {
        return false;
    };
    if y != 0.0 {
        whole_notches(y, lines_per_notch())
    } else {
        whole_notches(x, characters_per_notch())
    }
}

/// The lines one vertical wheel notch scrolls by.
pub(crate) fn lines_per_notch() -> f32 {
    per_notch(SPI_GETWHEELSCROLLLINES)
}

/// The characters one horizontal wheel notch scrolls by.
pub(crate) fn characters_per_notch() -> f32 {
    per_notch(SPI_GETWHEELSCROLLCHARS)
}

/// The lines or characters one notch scrolls by, for `action`. The backends
/// multiply notches by this, so the glide policy recognizes whole notches.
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
