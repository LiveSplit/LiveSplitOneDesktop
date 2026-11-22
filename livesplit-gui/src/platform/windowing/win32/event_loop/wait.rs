//! Waiting for the next message or deadline on the UI thread.
//!
//! This module owns the wait itself and the high-resolution timer that makes
//! deadlines precise. It deliberately does not own what happens before or
//! after a wait (dispatching messages and calling the handler), which is the
//! event loop's.

use crate::diagnostics;
use std::{
    io, ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FALSE, HANDLE, WAIT_FAILED},
    System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
        TIMER_ALL_ACCESS,
    },
    UI::WindowsAndMessaging::{MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT},
};

/// The waitable timer's unit: due times are counted in 100-nanosecond
/// intervals.
const TIMER_INTERVAL: Duration = Duration::from_nanos(100);

/// The longest wait passed to Windows at once. Wait timeouts are 32-bit
/// milliseconds with `INFINITE` reserved, so a far deadline waits in steps;
/// waking once every 49 days is free.
const LONGEST_WAIT: Duration = Duration::from_millis(u32::MAX as u64 - 1);

/// A high-resolution waitable timer. Message-wait timeouts have the system
/// timer's resolution (15.6 ms by default), which would delay timed work such
/// as caret blinks and animations by up to a frame; the timer is precise.
pub(crate) struct Timer(HANDLE);

impl Timer {
    /// A new timer, or None (reported) where high-resolution timers are
    /// unavailable (before Windows 10 version 1803). Waits then fall back to
    /// the message-wait timeout alone.
    pub(crate) fn new() -> Option<Self> {
        // SAFETY: No name or security attributes; the returned handle is
        // owned by the timer and closed on drop.
        let handle = unsafe {
            CreateWaitableTimerExW(
                ptr::null(),
                ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };

        if handle.is_null() {
            diagnostics::report(format_args!(
                "[event loop] No high-resolution timer, deadlines use the system timer: {}",
                io::Error::last_os_error()
            ));
            return None;
        }

        Some(Self(handle))
    }

    /// Arm the timer to signal once after `timeout`. Returns whether it is
    /// armed.
    fn arm(&self, timeout: Duration) -> bool {
        // Negative due times are relative. At least one interval, because a
        // zero due time would signal immediately and turn the wait into a
        // busy loop, and `timeout` is at most `LONGEST_WAIT`, so the count
        // fits.
        let intervals = (timeout.as_nanos() / TIMER_INTERVAL.as_nanos()).max(1) as i64;
        let due = -intervals;

        // SAFETY: The handle is this timer's live waitable timer; there is no
        // completion routine.
        let armed = unsafe { SetWaitableTimer(self.0, &due, 0, None, ptr::null(), FALSE) } != 0;

        if !armed {
            diagnostics::report(format_args!(
                "[event loop] Cannot arm the high-resolution timer: {}",
                io::Error::last_os_error()
            ));
        }

        armed
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: The timer owns this handle and nothing waits on it once the
        // event loop that owns the timer is gone.
        if unsafe { CloseHandle(self.0) } == 0 {
            diagnostics::report(format_args!(
                "[event loop] Cannot close the high-resolution timer: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

/// How long to wait from `now` for `deadline`: None waits for messages only,
/// zero does not wait.
fn timeout(deadline: Option<Instant>, now: Instant) -> Option<Duration> {
    deadline.map(|deadline| deadline.saturating_duration_since(now).min(LONGEST_WAIT))
}

/// The message-wait timeout in milliseconds for `timeout`, rounded up so the
/// wait never ends before the deadline (an early wake would only cost another
/// loop iteration that finds nothing due).
fn timeout_millis(timeout: Option<Duration>) -> u32 {
    match timeout {
        None => INFINITE,
        Some(timeout) => {
            let millis = timeout
                .as_nanos()
                .div_ceil(Duration::from_millis(1).as_nanos());
            // `timeout` is at most `LONGEST_WAIT`, below `INFINITE`.
            millis as u32
        }
    }
}

/// Block until a message arrives for this thread (including one that was
/// already peeked but not removed) or `deadline` passes. Returns at once when
/// the deadline already passed.
pub(crate) fn for_messages(timer: Option<&Timer>, deadline: Option<Instant>) {
    let timeout = timeout(deadline, Instant::now());

    if timeout == Some(Duration::ZERO) {
        return;
    }

    let armed = match (timer, timeout) {
        (Some(timer), Some(timeout)) => timer.arm(timeout).then_some(timer.0),
        _ => None,
    };
    let handles: &[HANDLE] = match &armed {
        Some(handle) => std::slice::from_ref(handle),
        None => &[],
    };
    // With the timer armed it ends the wait precisely; the message-wait
    // timeout is the fallback.
    let millis = if armed.is_some() {
        INFINITE
    } else {
        timeout_millis(timeout)
    };

    // SAFETY: `handles` lists `handles.len()` live handles (the armed timer,
    // or none). QS_ALLINPUT includes posted messages, so wakes and
    // accessibility requests end the wait as well as input; with
    // MWMO_INPUTAVAILABLE, messages that were already peeked do too.
    let result = unsafe {
        MsgWaitForMultipleObjectsEx(
            handles.len() as u32,
            handles.as_ptr(),
            millis,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };

    // A failed wait behaves like a spurious wake: the loop checks for
    // messages and deadlines again.
    if result == WAIT_FAILED {
        diagnostics::report(format_args!(
            "[event loop] Waiting for messages failed: {}",
            io::Error::last_os_error()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadlines_become_bounded_timeouts() {
        let now = Instant::now();

        assert_eq!(timeout(None, now), None);
        assert_eq!(
            timeout(Some(now + Duration::from_millis(5)), now),
            Some(Duration::from_millis(5))
        );
        // A passed deadline does not wait at all.
        assert_eq!(
            timeout(Some(now), now + Duration::from_secs(1)),
            Some(Duration::ZERO)
        );
        assert_eq!(
            timeout(Some(now + Duration::from_secs(60 * 86_400)), now),
            Some(LONGEST_WAIT)
        );
    }

    #[test]
    fn millisecond_timeouts_never_end_before_the_deadline() {
        assert_eq!(timeout_millis(None), INFINITE);
        assert_eq!(timeout_millis(Some(Duration::from_micros(1))), 1);
        assert_eq!(timeout_millis(Some(Duration::from_millis(16))), 16);
        assert_eq!(timeout_millis(Some(Duration::from_micros(16_001))), 17);
        assert!(timeout_millis(Some(LONGEST_WAIT)) < INFINITE);
    }
}
