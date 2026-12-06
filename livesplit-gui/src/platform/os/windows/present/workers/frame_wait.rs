//! Bridge DXGI's frame-ready handle into the runner without blocking the UI thread.
//!
//! Each swap chain has at most one outstanding wait. Idle windows do not wait
//! or send wakeups. The waiter carries only kernel handles and a tiny mailbox;
//! all renderer, DXGI and window operations stay on the event-loop thread.
use crate::{GuiResult, diagnostics, host::wake::WakeHandle};
use std::{
    io, mem,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
};

struct OwnedHandle(HANDLE);
// SAFETY: Windows kernel wait handles are explicitly usable across threads.
// The last Arc closes them only after the waiter has joined. This transfers no
// COM, Skia, or HWND ownership to the waiting thread.
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: The final owner runs after the waiter joins; no wait or signal
        // may access this uniquely owned kernel handle after it is closed.
        if let Err(error) = unsafe { CloseHandle(self.0) } {
            diagnostics::report(format_args!(
                "[rendering] Cannot close frame-wait handle: {error}"
            ));
        }
    }
}

#[derive(Default)]
struct State {
    waiting: bool,
    ready: bool,
    failed: bool,
    stopping: bool,
}
struct Shared {
    latency: OwnedHandle,
    stop: OwnedHandle,
    state: Mutex<State>,
    changed: Condvar,
}

pub(crate) struct FrameWaiter {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl FrameWaiter {
    /// Takes ownership of the handle returned by GetFrameLatencyWaitableObject.
    pub(crate) fn new(latency: HANDLE, wake: WakeHandle) -> GuiResult<Self> {
        if latency.is_invalid() {
            return Err(io::Error::other("DXGI did not return a frame-latency handle").into());
        }

        let latency = OwnedHandle(latency);
        let shared = Arc::new(Shared {
            latency,
            // SAFETY: An unnamed manual-reset event with default security has
            // no preconditions; `OwnedHandle` owns and closes it.
            stop: OwnedHandle(unsafe { CreateEventW(None, true, false, None)? }),
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        });
        let worker = shared.clone();
        let thread = thread::Builder::new()
            .name("dxgi-frame-ready".into())
            .spawn(move || {
                let mut state = worker.state.lock().unwrap();

                loop {
                    while !state.waiting && !state.stopping {
                        state = worker.changed.wait(state).unwrap();
                    }

                    if state.stopping {
                        break;
                    }

                    drop(state);
                    // The timeout is a device-health watchdog, never a frame cadence.
                    // A minimized/occluded window may legitimately stop signaling:
                    // wake the UI to check device health, but do not call that a
                    // failed device or continue rearming an inactive window.
                    //
                    // SAFETY: `worker` shares ownership of both handles, so they
                    // stay open for the whole wait.
                    let result = unsafe {
                        WaitForMultipleObjects(&[worker.stop.0, worker.latency.0], false, 5000)
                    };
                    state = worker.state.lock().unwrap();

                    if state.stopping || result == WAIT_OBJECT_0 {
                        break;
                    }

                    state.waiting = false;
                    state.ready = result.0 == WAIT_OBJECT_0.0 + 1;
                    state.failed = !state.ready && result != WAIT_TIMEOUT;
                    drop(state);
                    // Readiness is visible and the mailbox mutex is released
                    // before waking the specific loop that owns this waiter.
                    wake.wake();
                    state = worker.state.lock().unwrap();
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub(crate) fn try_acquire(&self) -> GuiResult<bool> {
        let mut state = self.shared.state.lock().unwrap();

        if state.failed {
            return Err(io::Error::other("DXGI frame-ready wait failed").into());
        }

        if mem::take(&mut state.ready) {
            return Ok(true);
        }

        if state.waiting {
            return Ok(false);
        }

        // The first frame (and an idle window's next frame) is often ready
        // already. Consume that signal without a thread wake or any UI blocking.
        // SAFETY: `self.shared` owns the open latency handle; a zero timeout
        // only polls it.
        match unsafe { WaitForSingleObject(self.shared.latency.0, 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => {
                state.waiting = true;
                self.shared.changed.notify_one();
                Ok(false)
            }
            _ => Err(io::Error::other("DXGI frame-ready handle could not be waited on").into()),
        }
    }

    /// Cancel any wait and join the worker, so it neither waits on the
    /// latency handle nor wakes its loop afterwards. Dropping the waiter
    /// stops it too; stopping it again does nothing.
    ///
    /// Stopping is final, for teardown only: no worker remains to deliver the
    /// wake an armed `try_acquire` relies on, so the owner must not ask for
    /// another frame afterwards.
    pub(crate) fn stop(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };

        self.shared.state.lock().unwrap().stopping = true;
        self.shared.changed.notify_one();

        // SAFETY: Shared retains the stop handle through the worker join below.
        if let Err(error) = unsafe { SetEvent(self.shared.stop.0) } {
            diagnostics::report(format_args!(
                "[rendering] Cannot signal frame-wait cancellation: {error}"
            ));
        }

        // Cancellation is part of the native wait set, so closing a minimized
        // window or falling back does not wait for another display refresh.
        // A failed join means the worker already panicked and its panic hook ran.
        let _ = thread.join();
    }
}

impl Drop for FrameWaiter {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::os::windows::present::workers::{
        frame_wait::*,
        test_support::{SHUTDOWN_TIMEOUT, WorkerExit},
    };

    use std::{
        sync::{OnceLock, Weak, mpsc},
        time::{Duration, Instant},
    };

    #[test]
    fn injected_wake_observes_published_readiness_without_the_mailbox_lock() -> GuiResult<()> {
        // Register a Weak target after construction but before arming demand.
        // The callback must not keep Shared alive or need a native event loop.
        let observed = Arc::new(OnceLock::<Weak<Shared>>::new());
        let callback_state = observed.clone();
        let (wake, wakes) = mpsc::channel();
        let target = WakeHandle::from_callback(move || {
            let shared = callback_state
                .get()
                .expect("the test registers Shared before arming a wait")
                .upgrade()
                .expect("the running worker retains Shared through its callback");
            let state = shared
                .state
                .try_lock()
                .expect("wake delivery must release the waiter's mailbox mutex first");
            let published = (state.waiting, state.ready, state.failed, state.stopping);
            drop(state);

            assert!(
                wake.send(published).is_ok(),
                "the receiver remains alive until worker shutdown is observed"
            );
        });
        // SAFETY: An unnamed auto-reset event stands in for the latency signal.
        // FrameWaiter takes ownership and keeps it live until its worker joins.
        let latency = unsafe { CreateEventW(None, false, false, None)? };
        let waiter = FrameWaiter::new(latency, target)?;
        assert!(observed.set(Arc::downgrade(&waiter.shared)).is_ok());
        assert!(!waiter.try_acquire()?);
        // SAFETY: The waiter owns this live kernel event for the entire call.
        unsafe { SetEvent(latency)? };

        assert_eq!(
            wakes.recv_timeout(SHUTDOWN_TIMEOUT)?,
            (false, true, false, false)
        );

        assert!(waiter.try_acquire()?);
        drop(waiter);
        // The callback owns the only sender. Disconnection proves that joining
        // the real worker also releases the injected target, without extra wakes.
        assert_eq!(wakes.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        Ok(())
    }

    #[test]
    fn waits_are_nonblocking_coalesced_and_cancellable() {
        // SAFETY: An unnamed auto-reset event has no preconditions; the
        // waiter takes ownership of it below.
        let signal = unsafe { CreateEventW(None, false, true, None).unwrap() };
        let waiter = FrameWaiter::new(signal, WakeHandle::from_callback(|| {})).unwrap();
        assert!(waiter.try_acquire().unwrap());
        let start = Instant::now();

        for _ in 0..100 {
            assert!(!waiter.try_acquire().unwrap());
        }

        assert!(start.elapsed() < Duration::from_secs(1));

        // SAFETY: The live waiter still owns, and so keeps open, `signal`.
        unsafe {
            SetEvent(signal).unwrap();
        }

        let timeout = Instant::now() + Duration::from_secs(1);

        while !waiter.try_acquire().unwrap() {
            assert!(Instant::now() < timeout);
            thread::sleep(Duration::from_millis(1));
        }

        // One native signal admits exactly one frame. Start another wait and
        // cancel it: closing a window must not wait for the 5-second watchdog.
        assert!(!waiter.try_acquire().unwrap());
        let start = Instant::now();
        drop(waiter);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    fn unready_waiter() -> GuiResult<FrameWaiter> {
        // SAFETY: This creates an unnamed, initially unsignaled kernel event.
        // FrameWaiter::new takes its sole ownership even if construction fails.
        let latency = unsafe { CreateEventW(None, false, false, None)? };
        FrameWaiter::new(latency, WakeHandle::from_callback(|| {}))
    }

    #[track_caller]
    fn assert_waiter_shutdown(waiter: FrameWaiter) -> GuiResult<()> {
        let shared = Arc::downgrade(&waiter.shared);

        // SAFETY: The actual waiter owns its live stop event throughout capture;
        // its destructor cannot run until it is moved into the closure below.
        let exit = unsafe {
            WorkerExit::capture(
                waiter
                    .thread
                    .as_ref()
                    .expect("a newly constructed waiter owns its worker until Drop"),
                waiter.shared.stop.0.0,
            )?
        };

        exit.assert_shutdown(|| drop(waiter));

        assert!(
            shared.upgrade().is_none(),
            "neither the owner nor its stopped worker may retain Shared"
        );

        Ok(())
    }

    #[test]
    fn idle_drop_terminates_worker_signals_stop_and_releases_shared() -> GuiResult<()> {
        assert_waiter_shutdown(unready_waiter()?)
    }

    #[test]
    fn armed_drop_terminates_worker_signals_stop_and_releases_shared() -> GuiResult<()> {
        let waiter = unready_waiter()?;
        assert!(!waiter.try_acquire()?);
        // This arms real demand with no latency signal. It intentionally does
        // not claim that the worker has entered its kernel wait before Drop.
        assert_waiter_shutdown(waiter)
    }

    #[test]
    fn explicit_stop_terminates_the_worker_once_before_drop() -> GuiResult<()> {
        let mut waiter = unready_waiter()?;
        assert!(!waiter.try_acquire()?);
        let shared = Arc::downgrade(&waiter.shared);

        // SAFETY: The waiter owns its live stop event throughout capture, and
        // stopping it below does not close that event.
        let exit = unsafe {
            WorkerExit::capture(
                waiter
                    .thread
                    .as_ref()
                    .expect("a newly constructed waiter owns its worker until stopped"),
                waiter.shared.stop.0.0,
            )?
        };

        exit.assert_shutdown(|| waiter.stop());
        assert!(waiter.thread.is_none(), "stopping joins the worker");

        // A presenter stops its waiter before teardown and drops it later;
        // neither the second stop nor the drop may wait or fail again.
        waiter.stop();
        drop(waiter);
        assert!(
            shared.upgrade().is_none(),
            "neither the owner nor its stopped worker may retain Shared"
        );

        Ok(())
    }
}
