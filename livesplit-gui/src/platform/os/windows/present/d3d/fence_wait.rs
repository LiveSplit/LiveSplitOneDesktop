//! What a finished wait for GPU work means for its result and its event.
//!
//! A wait for the device's queue fence registers an event that no other
//! notification refers to (see `fence_event`), so a signal on that event can
//! only be the awaited value's notification. This module decides, from how
//! the native wait ended and whether the fence then reported the value as
//! complete, whether the work finished and whether the event may be reused.
//! It touches no native objects, so the decision is testable without a GPU.

use std::io;
use windows::{Win32::Foundation::E_OUTOFMEMORY, core::HRESULT};

/// How the native wait on a wait's own event ended.
pub(crate) enum Wake {
    /// The fence notification signaled the event. Device removal completes
    /// every fence value and so signals it too, whether the queued work ran
    /// fully, partly or not at all. A removed device runs nothing more, so
    /// releasing or resizing the buffers is safe either way, which is all
    /// resizing and teardown need.
    Signaled,
    /// The timeout ran out first.
    TimedOut,
    /// The wait itself failed, with the OS error it reported.
    Failed(io::Error),
}

/// What happens to a wait's event once the wait is over.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EventFate {
    /// No notification refers to the event, so the next wait may use it:
    /// either the notification signaled it and the wait consumed the signal,
    /// or the fence never stored the registration.
    Reuse,
    /// The notification may still arrive. D3D12 delivers the CPU notification
    /// separately from updating the fence value, so seeing the value complete
    /// does not prove the event was already signaled. The event may be used
    /// or closed again only once its late signal has been observed.
    Retire,
}

/// Whether the awaited work finished, given how the wait ended and whether the
/// fence afterwards reports the awaited value as `completed`, and what happens
/// to the event.
///
/// Work that finished just as the wait timed out counts as finished. A failed
/// wait is reported as such even then, so the native failure is not hidden.
pub(crate) fn settle(wake: Wake, completed: bool) -> (io::Result<()>, EventFate) {
    match wake {
        Wake::Signaled => (Ok(()), EventFate::Reuse),
        Wake::TimedOut if completed => (Ok(()), EventFate::Retire),
        Wake::TimedOut => (
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "GPU fence timed out during surface teardown",
            )),
            EventFate::Retire,
        ),
        Wake::Failed(error) => (Err(error), EventFate::Retire),
    }
}

/// What happens to an event whose registration the fence rejected with `code`.
///
/// D3D12 documents E_OUTOFMEMORY as the kernel failing to store the event, so
/// no notification refers to it. Any other failure says nothing about whether
/// the request was stored, so that event is treated as if one were pending.
pub(crate) fn rejected_registration(code: HRESULT) -> EventFate {
    if code == E_OUTOFMEMORY {
        EventFate::Reuse
    } else {
        EventFate::Retire
    }
}

#[cfg(test)]
mod tests {
    //! The ways a wait can end, without a GPU or native event.

    use super::*;

    #[test]
    fn a_signaled_wait_finished_and_its_event_can_be_reused() {
        let (result, fate) = settle(Wake::Signaled, true);

        assert!(result.is_ok());
        assert_eq!(fate, EventFate::Reuse);
    }

    #[test]
    fn a_timed_out_wait_retires_its_event_whether_or_not_the_work_finished() {
        let (result, fate) = settle(Wake::TimedOut, false);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(fate, EventFate::Retire);

        // The notification for work that finished as the wait timed out may
        // still be on its way.
        let (result, fate) = settle(Wake::TimedOut, true);
        assert!(result.is_ok());
        assert_eq!(fate, EventFate::Retire);
    }

    #[test]
    fn only_a_registration_the_kernel_could_not_store_leaves_the_event_reusable() {
        use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};

        assert_eq!(rejected_registration(E_OUTOFMEMORY), EventFate::Reuse);
        assert_eq!(rejected_registration(E_INVALIDARG), EventFate::Retire);
        assert_eq!(rejected_registration(E_FAIL), EventFate::Retire);
    }

    #[test]
    fn a_failed_wait_is_an_error_even_if_the_work_finished_meanwhile() {
        let failure = || Wake::Failed(io::Error::other("fixture wait failure"));

        for completed in [false, true] {
            let (result, fate) = settle(failure(), completed);

            assert_eq!(result.unwrap_err().to_string(), "fixture wait failure");
            assert_eq!(fate, EventFate::Retire);
        }
    }
}
