//! Windows UI preferences and instance-owned native change observation.
//!
//! Queries happen on startup and notifications, never during drawing. The native
//! window callback only records a change and wakes the originating loop; it must
//! not query preferences or reenter application state while Windows dispatches.

mod observer;

use crate::{diagnostics, platform::preferences::CaretBlink};
pub(crate) use observer::{Changes, WindowObserver};
use std::{io, time::Duration};
use windows_sys::Win32::{
    System::Threading::INFINITE,
    UI::{Input::KeyboardAndMouse::GetDoubleClickTime, WindowsAndMessaging::GetCaretBlinkTime},
};

// Native tooltip controls derive their initial delay from double-click timing.
// Keep the documented 500 ms default only for an unavailable/invalid first read.
// https://learn.microsoft.com/windows/win32/controls/ttm-setdelaytime
pub(crate) const DEFAULT_TOOLTIP_DELAY: Duration = Duration::from_millis(500);
// GetDoubleClickTime documents this maximum in milliseconds.
const MAX_DOUBLE_CLICK_INTERVAL_MS: u32 = 5000;

pub(crate) fn tooltip_delay() -> Option<Duration> {
    // SAFETY: this query has no pointer, handle or thread prerequisites.
    let interval = unsafe { GetDoubleClickTime() };
    let delay = decode_tooltip_delay(interval);

    if delay.is_none() {
        diagnostics::report(format_args!(
            "Invalid Windows double-click interval for tooltip timing: {interval} ms"
        ));
    }

    delay
}

fn decode_tooltip_delay(interval: u32) -> Option<Duration> {
    (1..=MAX_DOUBLE_CLICK_INTERVAL_MS)
        .contains(&interval)
        .then(|| Duration::from_millis(u64::from(interval)))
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
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn tooltip_initial_delay_follows_the_native_double_click_interval() {
        for interval in [1, 500, 700, 5000] {
            assert_eq!(
                decode_tooltip_delay(interval),
                Some(Duration::from_millis(interval as u64))
            );
        }

        for invalid in [0, 5001, u32::MAX] {
            assert_eq!(decode_tooltip_delay(invalid), None);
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
