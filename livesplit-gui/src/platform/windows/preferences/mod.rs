//! Windows UI preferences and instance-owned native change observation.
//!
//! Queries happen on startup and notifications, never during drawing. The native
//! window callback only records a change and wakes the originating loop; it must
//! not query preferences or reenter application state while Windows dispatches.

mod observer;

use crate::{diagnostics, platform::preferences::CaretBlink};
pub(crate) use observer::{Changes, WindowObserver};
use std::io;
use windows_sys::Win32::{System::Threading::INFINITE, UI::WindowsAndMessaging::GetCaretBlinkTime};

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
