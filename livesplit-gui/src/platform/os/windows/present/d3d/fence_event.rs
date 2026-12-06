//! The events the device's fence waits register, and when each may be reused
//! or closed.
//!
//! A wait asks the D3D12 fence to signal an auto-reset event once a value
//! completes. D3D12 documents no way to cancel that request, and does not say
//! how it refers to the event until it delivers the notification. So an event
//! whose notification has not been observed must neither be registered again,
//! where its late signal would wake a later wait too early, nor be closed. This
//! module keeps one event ready for the next wait, retires the events of waits
//! that gave up, and returns a retired event to use once its signal has
//! arrived. Everything here runs on the event-loop thread that owns the device.

use crate::{diagnostics, platform::os::windows::present::d3d::fence_wait::EventFate};
use std::io;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, WaitForSingleObject},
};

/// A Win32 wait timeout that only checks an event's state, in milliseconds.
const POLL_MILLIS: u32 = 0;

/// An auto-reset event that at most one fence notification refers to at a
/// time. `FenceEvents` drops one only when no notification refers to it.
pub(crate) struct Event(HANDLE);

impl Event {
    fn new() -> io::Result<Self> {
        // SAFETY: An unnamed auto-reset event with default security has no
        // preconditions; `Event` owns and closes the handle.
        let handle = unsafe { CreateEventW(None, false, false, None) }?;

        Ok(Self(handle))
    }

    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }

    /// Whether the event is signaled, consuming the signal if so.
    fn take_signal(&self) -> io::Result<bool> {
        // SAFETY: The event is live and only polled on this thread.
        match unsafe { WaitForSingleObject(self.0, POLL_MILLIS) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            // An event is never abandoned, so this is WAIT_FAILED, whose cause
            // the thread's last error holds until the next OS call.
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: This event owns the handle, and `FenceEvents` drops it only
        // when no fence notification refers to it. Reporting failure must not
        // interrupt other drops.
        if let Err(error) = unsafe { CloseHandle(self.0) } {
            diagnostics::report(format_args!(
                "[rendering] Cannot close GPU fence event: {error}"
            ));
        }
    }
}

/// The fence events of one device.
pub(crate) struct FenceEvents {
    /// An event no notification refers to, for the next wait. Keeping it
    /// between waits means a healthy wait allocates nothing and cannot fail
    /// to allocate; only a wait after one that gave up may need a new event.
    ready: Option<Event>,
    /// Events whose notification may still arrive: their wait timed out or
    /// failed before observing it, or their registration failed in a way that
    /// leaves open whether one was stored. This grows by one event per such
    /// wait, each of which already cost a full fence timeout or a failed
    /// D3D12 or Win32 call, and shrinks as late signals arrive.
    retired: Vec<Event>,
}

impl FenceEvents {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            ready: Some(Event::new()?),
            retired: Vec::new(),
        })
    }

    /// An event no notification refers to, for the next wait. Only a wait
    /// after one whose event was retired may need to allocate a new event,
    /// and only then can this fail.
    pub(crate) fn take(&mut self) -> io::Result<Event> {
        self.reclaim();

        match self.ready.take() {
            Some(event) => Ok(event),
            None => Event::new(),
        }
    }

    /// Return the event of a finished wait, which `fate` says whether its
    /// notification was observed.
    pub(crate) fn give_back(&mut self, event: Event, fate: EventFate) {
        match fate {
            // `take` emptied `ready`, so this keeps no second event.
            EventFate::Reuse => self.ready = Some(event),
            EventFate::Retire => self.retired.push(event),
        }
    }

    /// Return retired events whose late notification has arrived to use. The
    /// first becomes the ready event if there is none, the rest are closed.
    /// An event that cannot be polled stays retired.
    fn reclaim(&mut self) {
        let mut index = 0;

        while index < self.retired.len() {
            match self.retired[index].take_signal() {
                Ok(true) => {
                    let event = self.retired.swap_remove(index);
                    self.ready.get_or_insert(event);
                }
                Ok(false) => index += 1,
                Err(error) => {
                    diagnostics::report(format_args!(
                        "[rendering] Cannot poll a retired GPU fence event: {error}"
                    ));
                    index += 1;
                }
            }
        }
    }
}

impl Drop for FenceEvents {
    fn drop(&mut self) {
        self.reclaim();

        // A notification that has not arrived by now may still refer to these
        // events, even if it arrives later, so they stay open until the
        // process exits.
        for event in self.retired.drain(..) {
            diagnostics::report(format_args!(
                "[rendering] Keeping a GPU fence event open for a pending notification"
            ));
            std::mem::forget(event);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Retiring and reclaiming real events, signaled by hand in place of a
    //! fence. Needs no GPU or window.

    use super::*;
    use windows::Win32::System::Threading::SetEvent;

    #[track_caller]
    fn signal(event: &Event) {
        // SAFETY: The borrow keeps the event, and so its handle, live.
        unsafe { SetEvent(event.handle()) }.expect("signaling a live event succeeds");
    }

    #[test]
    fn a_reused_event_serves_the_next_wait() {
        let mut events = FenceEvents::new().expect("creating an event needs no GPU");
        let event = events.take().expect("the ready event");
        let handle = event.handle();

        events.give_back(event, EventFate::Reuse);

        assert_eq!(events.take().expect("the same event").handle(), handle);
    }

    #[test]
    fn a_retired_event_returns_to_use_once_its_signal_arrives() {
        let mut events = FenceEvents::new().expect("creating an event needs no GPU");
        let retired = events.take().expect("the ready event");
        let handle = retired.handle();
        events.give_back(retired, EventFate::Retire);

        // Without its signal, the next wait gets a different event.
        let other = events.take().expect("a new event");
        assert_ne!(other.handle(), handle);
        assert_eq!(events.retired.len(), 1);

        // The late notification arrives while the other event is in use.
        signal(&events.retired[0]);
        let reclaimed = events.take().expect("the reclaimed event");
        assert_eq!(reclaimed.handle(), handle);
        assert!(events.retired.is_empty());

        // Taking it consumed the late signal, so it cannot wake a later wait.
        assert!(
            !reclaimed
                .take_signal()
                .expect("polling a live event succeeds")
        );

        // Retire it once more with its signal already there, so dropping the
        // events reclaims and closes it instead of leaving it open.
        signal(&reclaimed);
        events.give_back(other, EventFate::Reuse);
        events.give_back(reclaimed, EventFate::Retire);
    }

    #[test]
    fn an_event_that_cannot_be_polled_reports_why() {
        use windows::Win32::System::Threading::{CREATE_EVENT, CreateEventExW, EVENT_MODIFY_STATE};

        // A handle without the right to wait on the event makes the poll
        // fail with WAIT_FAILED, as a broken handle would, without touching
        // any other test's handle.
        //
        // SAFETY: An unnamed auto-reset event with default security has no
        // preconditions; the `Event` below owns and closes the handle.
        let handle = unsafe { CreateEventExW(None, None, CREATE_EVENT(0), EVENT_MODIFY_STATE.0) }
            .expect("creating an event needs no GPU");
        let event = Event(handle);

        let error = event.take_signal().expect_err("the handle may not wait");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
}
