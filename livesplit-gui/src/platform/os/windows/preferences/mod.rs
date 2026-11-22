//! Windows UI preferences and instance-owned native change observation.
//!
//! Queries happen on startup and notifications, never during drawing. The native
//! window callback only records a change and wakes the originating loop; it must
//! not query preferences or reenter application state while Windows dispatches.

mod contrast;
mod observer;

pub(crate) use contrast::read as contrast;

use crate::{
    BackgroundExecutor, ClickSettings,
    appearance::theme::{CaretWidth, Contrast, Motion},
    diagnostics,
    graphics::Rect,
    platform::desktop::preferences::CaretBlink,
};
pub(crate) use observer::{Changes, WindowObserver};
use std::{io, time::Duration};
use windows_sys::Win32::{
    System::Threading::INFINITE,
    UI::{
        Input::KeyboardAndMouse::GetDoubleClickTime,
        WindowsAndMessaging::{
            GetCaretBlinkTime, GetSystemMetrics, SM_CXDOUBLECLK, SM_CYDOUBLECLK, SPI_GETCARETWIDTH,
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        },
    },
};

// Native tooltip controls derive their initial delay from double-click timing.
// Keep the documented 500 ms default only for an unavailable/invalid first read.
// https://learn.microsoft.com/windows/win32/controls/ttm-setdelaytime
pub(crate) const DEFAULT_TOOLTIP_DELAY: Duration = Duration::from_millis(500);
// A failed first observation must not enable motion against a user's preference.
pub(crate) const DEFAULT_MOTION: Motion = Motion::Reduced;

impl Changes {
    pub(crate) fn start(&mut self, _executor: BackgroundExecutor) {
        // Windows subscriptions use existing UI-thread windows, not a worker.
    }

    pub(crate) fn refresh(&mut self, _force: bool) {}

    pub(crate) fn visual(&self) -> (Option<Motion>, Option<Contrast>) {
        (motion(), contrast())
    }
}

// GetDoubleClickTime documents this maximum in milliseconds.
const MAX_DOUBLE_CLICK_INTERVAL_MS: u32 = 5000;
// Four physical pixels is the conventional Windows repeat rectangle used only
// when an initial native read fails. Later failures keep the last observed size.
const FALLBACK_DOUBLE_CLICK_EXTENT_PX: u32 = 4;

// Native defaults are a 500 ms interval and a four-physical-pixel rectangle.
// Use these only until the first successful observation; never replace a known
// setting with guesses after a query failure.
pub(crate) const DEFAULT_CLICKS: ClickPreferences = ClickPreferences {
    interval: DEFAULT_TOOLTIP_DELAY,
    width: FALLBACK_DOUBLE_CLICK_EXTENT_PX,
    height: FALLBACK_DOUBLE_CLICK_EXTENT_PX,
};

/// Unscaled physical-pixel observation; resolve only at input translation, when
/// the receiving window's current scale is known. No native queries occur there.
#[derive(Clone, Copy)]
pub(crate) struct ClickPreferences {
    pub(crate) interval: Duration,
    width: u32,
    height: u32,
}

impl ClickPreferences {
    pub(crate) fn logical(self, scale_factor: f64) -> ClickSettings {
        // Native rectangles have integer edges around the first press. Round
        // before scaling so odd dimensions retain exactly the native pixel area.
        // https://learn.microsoft.com/windows/win32/inputdev/about-mouse-input
        let scale = scale_factor as f32;
        let left = self.width / 2;
        let top = self.height / 2;
        ClickSettings::within_rectangle(
            self.interval,
            Rect::new(
                -(left as f32) / scale,
                -(top as f32) / scale,
                (self.width - left) as f32 / scale,
                (self.height - top) as f32 / scale,
            ),
        )
        // A malformed scale must not turn invalid geometry into an unbounded
        // repeat area. Failed observations instead retain the cached setting.
        .unwrap_or(ClickSettings::SINGLE)
    }
}

pub(crate) fn clicks() -> Option<ClickPreferences> {
    let interval = double_click_interval()?;

    // SAFETY: these metric queries require neither pointers nor native handles.
    let (width, height) = unsafe {
        (
            GetSystemMetrics(SM_CXDOUBLECLK),
            GetSystemMetrics(SM_CYDOUBLECLK),
        )
    };

    let decoded = decode_clicks(interval, width, height);

    if decoded.is_none() {
        diagnostics::report(format_args!(
            "Invalid Windows double-click rectangle: {width} x {height} pixels"
        ));
    }

    decoded
}

fn decode_clicks(interval: Duration, width: i32, height: i32) -> Option<ClickPreferences> {
    (width > 0 && height > 0).then_some(ClickPreferences {
        interval,
        width: width as u32,
        height: height as u32,
    })
}

pub(crate) fn tooltip_delay() -> Option<Duration> {
    double_click_interval()
}

pub(crate) fn motion() -> Option<Motion> {
    let mut animations: i32 = 0;

    // SAFETY: this read-only action writes exactly one BOOL into live storage.
    // It neither changes system settings nor retains the supplied pointer.
    let success = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut animations as *mut i32).cast(),
            0,
        )
    };

    if success == 0 {
        diagnostics::report(format_args!(
            "Cannot read Windows client-area animation preference: {}",
            io::Error::last_os_error()
        ));
        return None;
    }

    // This is the accessibility animation switch, not an individual menu fade
    // effect. The existing WM_SETTINGCHANGE observer invalidates this snapshot.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow
    Some(decode_motion(animations))
}

fn decode_motion(animations: i32) -> Motion {
    if animations == 0 {
        Motion::Reduced
    } else {
        Motion::Full
    }
}

fn double_click_interval() -> Option<Duration> {
    // SAFETY: this query has no pointer, handle or thread prerequisites.
    let interval = unsafe { GetDoubleClickTime() };
    let delay = decode_double_click_interval(interval);

    if delay.is_none() {
        diagnostics::report(format_args!(
            "Invalid Windows double-click interval: {interval} ms"
        ));
    }

    delay
}

fn decode_double_click_interval(interval: u32) -> Option<Duration> {
    (1..=MAX_DOUBLE_CLICK_INTERVAL_MS)
        .contains(&interval)
        .then(|| Duration::from_millis(u64::from(interval)))
}

pub(crate) fn caret_width() -> Option<CaretWidth> {
    let mut width: u32 = 0;
    // SAFETY: this read-only action writes one DWORD into live storage and does
    // not retain the pointer or change system settings.
    let success =
        unsafe { SystemParametersInfoW(SPI_GETCARETWIDTH, 0, (&mut width as *mut u32).cast(), 0) };

    if success == 0 {
        diagnostics::report(format_args!(
            "Cannot read Windows caret width: {}",
            io::Error::last_os_error()
        ));
        return None;
    }

    // Unlike mouse metrics, this value is not pre-scaled for monitor DPI. Keep
    // it in logical pixels, as WPF does, and let each canvas apply its own scale.
    // Dividing by window DPI here would shrink the user's accessibility choice.
    // https://github.com/dotnet/wpf/blob/main/src/Microsoft.DotNet.Wpf/src/PresentationFramework/System/Windows/SystemParameters.cs
    let decoded = CaretWidth::new(width);

    if decoded.is_none() {
        diagnostics::report(format_args!("Invalid Windows caret width: {width}"));
    }

    decoded
}

pub(crate) fn caret_blink() -> Option<CaretBlink> {
    // SAFETY: GetCaretBlinkTime has no pointer, handle or thread prerequisites.
    let interval = unsafe { GetCaretBlinkTime() };

    let decoded = decode_caret_blink(interval);

    if decoded.is_none() {
        diagnostics::report(format_args!(
            "Cannot read Windows caret blink time: {}",
            io::Error::last_os_error()
        ));
    }

    decoded
}

fn decode_caret_blink(interval: u32) -> Option<CaretBlink> {
    if interval == INFINITE {
        Some(CaretBlink::STEADY)
    } else {
        CaretBlink::from_millis(interval, interval)
    }
}

#[cfg(test)]
mod tests {
    use crate::{graphics::Point, platform::os::windows::preferences::*};
    use std::time::{Duration, Instant};

    #[test]
    fn client_area_animation_uses_native_bool_semantics() {
        assert_eq!(decode_motion(0), Motion::Reduced);
        assert_eq!(decode_motion(1), Motion::Full);
        assert_eq!(decode_motion(-1), Motion::Full);
    }

    #[test]
    fn native_rectangle_boundaries_follow_the_receiving_windows_scale() {
        let interval = Duration::from_millis(700);
        let physical = decode_clicks(interval, 5, 6).unwrap();

        for scale in [1.0, 1.25, 1.5, 2.0] {
            let zero = Point::new(0.0, 0.0);
            let point = |x, y| Point::new(x / scale as f32, y / scale as f32);
            let settings = physical.logical(scale);
            assert!(settings.is_repeat(interval, zero, point(-2.0, -3.0)));
            assert!(settings.is_repeat(interval, zero, point(2.0, 2.0)));
            assert!(!settings.is_repeat(interval, zero, point(3.0, 0.0)));
            assert!(!settings.is_repeat(interval, zero, point(0.0, 3.0)));
        }

        for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(physical.logical(invalid), ClickSettings::SINGLE);
        }

        for (width, height) in [(0, 4), (4, 0), (-1, 4), (4, -1)] {
            assert!(decode_clicks(interval, width, height).is_none());
        }
    }

    #[test]
    fn tooltip_initial_delay_follows_the_native_double_click_interval() {
        for interval in [1, 500, 700, 5000] {
            assert_eq!(
                decode_double_click_interval(interval),
                Some(Duration::from_millis(interval as u64))
            );
        }

        for invalid in [0, 5001, u32::MAX] {
            assert_eq!(decode_double_click_interval(invalid), None);
        }
    }

    #[test]
    fn native_blink_time_is_one_phase_and_infinite_disables_wakes() {
        let now = Instant::now();
        let blink = decode_caret_blink(700).unwrap();

        assert_eq!(
            blink.sample(now, now),
            (true, Some(now + Duration::from_millis(700)))
        );

        assert_eq!(
            blink.sample(now, now + Duration::from_millis(700)),
            (false, Some(now + Duration::from_millis(1400)))
        );

        assert_eq!(
            decode_caret_blink(INFINITE).unwrap().sample(now, now),
            (true, None)
        );

        assert!(decode_caret_blink(0).is_none(), "zero is a failed OS query");
    }
}
