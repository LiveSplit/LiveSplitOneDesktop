//! Demand-driven Windows frame pacing on the compositor's clock, independent of
//! a D3D device.
//!
//! Every window shares one waiter: software windows are admitted on its ticks
//! alone, GPU windows on a tick and then DXGI's frame-latency handle. A request
//! names the next clock tick; repeated UI events reuse it, and no further wait
//! is armed until more work is requested. The UI thread never blocks on the
//! display. Older Windows keeps the timer fallback because this API is resolved
//! dynamically from Windows 11.
use crate::{GuiResult, diagnostics, host::wake::WakeHandle};
use std::{
    io, mem, ptr,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE, WAIT_OBJECT_0},
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Threading::{CreateEventW, SetEvent},
        },
    },
    core,
};

struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: The owned DLL reference outlives the joined worker/export.
        if !self.0.is_null() && unsafe { FreeLibrary(self.0) } == 0 {
            diagnostics::report(format_args!(
                "[rendering] Cannot release compositor DLL: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

struct StopEvent(HANDLE);
// SAFETY: Kernel event handles support cross-thread signaling and waiting. The
// shared owner outlives the worker, and only its final drop closes the handle.
unsafe impl Send for StopEvent {}
unsafe impl Sync for StopEvent {}
impl Drop for StopEvent {
    fn drop(&mut self) {
        // SAFETY: Shared's final owner runs after its worker joins.
        if unsafe { CloseHandle(self.0) } == 0 {
            diagnostics::report(format_args!(
                "[rendering] Cannot close compositor stop event: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

#[derive(Default)]
struct State {
    generation: u64,
    requested: bool,
    stopping: bool,
    retry_at: Option<Instant>,
}
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    stop: StopEvent,
}

pub(crate) struct CompositorClock {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    // Keep the export loaded until Drop has cancelled and joined the worker.
    _library: Option<Library>,
}

impl CompositorClock {
    pub(crate) fn new(wake: WakeHandle) -> GuiResult<Option<Self>> {
        type Wait = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;
        // SAFETY: The module name is a NUL-terminated wide string constant.
        // If no module of that name is loaded yet, only System32 is searched,
        // so a DLL planted beside the executable is not picked up; a module
        // named dcomp.dll that is already loaded is returned as it is.
        // `Library` owns the reference and frees it in `Drop`.
        let library = Library(unsafe {
            LoadLibraryExW(
                core::w!("dcomp.dll"),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        });

        if library.0.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        // SAFETY: `library` is a loaded module, and the export name is a
        // NUL-terminated C string literal.
        let Some(export) = (unsafe {
            GetProcAddress(
                library.0,
                c"DCompositionWaitForCompositorClock".as_ptr().cast(),
            )
        }) else {
            return Ok(None);
        };
        // SAFETY: This is the documented ABI of the named dcomp.dll export.
        let wait: Wait = unsafe { mem::transmute(export) };
        // SAFETY: `wait` receives one handle, `stop`, which `start` keeps open
        // until the worker making this call has joined, and the library stays
        // loaded (`clock._library`) until after that join as well.
        let mut clock = Self::start(wake, move |stop| unsafe {
            // Including cancellation makes shutdown independent of refresh.
            // Bound the native wait as well: disconnected adapters can stop
            // ticking. A timeout is failure recovery, never a frame cadence.
            wait(1, &stop, 100)
        })?;
        clock._library = Some(library);
        Ok(Some(clock))
    }

    /// Start the waiter with `wait` standing in for the native tick wait. It
    /// receives the cancellation event and returns a `WaitForMultipleObjects`
    /// result where index 1 is a tick. Tests inject their own ticks here.
    pub(crate) fn start(
        wake: WakeHandle,
        wait: impl Fn(HANDLE) -> u32 + Send + 'static,
    ) -> GuiResult<Self> {
        // SAFETY: An unnamed manual-reset event with default security has no
        // preconditions; `StopEvent` owns and closes the handle.
        let stop = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };

        if stop.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            stop: StopEvent(stop),
        });
        let worker = shared.clone();
        let thread = thread::Builder::new()
            .name("compositor-frame-ready".into())
            .spawn(move || {
                let mut state = worker.state.lock().unwrap();

                loop {
                    while !state.requested && !state.stopping {
                        state = worker.changed.wait(state).unwrap();
                    }

                    if state.stopping {
                        break;
                    }

                    drop(state);
                    let result = wait(worker.stop.0);
                    state = worker.state.lock().unwrap();

                    if state.stopping || result == WAIT_OBJECT_0 {
                        break;
                    }

                    // With one supplied handle, index one denotes the clock;
                    // index zero denotes cancellation. Errors/display sleep can
                    // return immediately, so never retry them in a tight loop.
                    let ready = result == WAIT_OBJECT_0 + 1;

                    if ready {
                        if state.retry_at.take().is_some() {
                            diagnostics::report(format_args!(
                                "[rendering] compositor clock recovered"
                            ));
                        }
                    } else {
                        if state.retry_at.is_none() {
                            diagnostics::report(format_args!(
                                "[rendering] compositor clock unavailable ({result:#x}); \
                                 pacing without it until recovery"
                            ));
                        }

                        state.retry_at = Some(Instant::now() + Duration::from_secs(1));
                    }

                    state.generation += 1;
                    state.requested = false;
                    drop(state);
                    // Publish the tick/fallback state and release its mutex
                    // before notifying this clock's originating event loop.
                    wake.wake();
                    state = worker.state.lock().unwrap();
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
            _library: None,
        })
    }

    pub(crate) fn available(&self) -> bool {
        self.shared.state.lock().unwrap().retry_at.is_none()
    }

    pub(crate) fn frame_ready(&self, ticket: &mut Option<u64>) -> bool {
        let mut state = self.shared.state.lock().unwrap();

        if let Some(retry_at) = state.retry_at {
            // Retry only when a window actually asks for work. Idle/minimized
            // applications neither poll the clock nor keep the display awake.
            if Instant::now() >= retry_at && !state.requested {
                state.requested = true;
                self.shared.changed.notify_one();
            }
            *ticket = None;
            return true;
        }

        let target = *ticket.get_or_insert(state.generation + 1);

        if state.generation >= target {
            // Do not consume the ticket here: queue_ready_redraw and WM_PAINT
            // may both check readiness before the frame is actually rendered.
            return true;
        }

        if !state.requested {
            state.requested = true;
            self.shared.changed.notify_one();
        }

        false
    }
}

impl Drop for CompositorClock {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().stopping = true;
        self.shared.changed.notify_one();

        // SAFETY: Shared retains the stop handle until after the worker joins.
        if unsafe { SetEvent(self.shared.stop.0) } == 0 {
            diagnostics::report(format_args!(
                "[rendering] Cannot signal compositor cancellation: {}",
                io::Error::last_os_error()
            ));
        }

        if let Some(thread) = self.thread.take() {
            // A failed join means the worker already panicked and its panic hook ran.
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::platform::os::windows::present::workers::{
        compositor_clock::*,
        test_support::{NATIVE_WAIT_WATCHDOG_MS, SHUTDOWN_TIMEOUT, WorkerExit},
    };

    use std::sync::{
        OnceLock, Weak,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };

    use windows_sys::Win32::{
        Foundation::WAIT_TIMEOUT,
        System::Threading::{WaitForMultipleObjects, WaitForSingleObject},
    };

    #[track_caller]
    fn until(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);

        while !predicate() {
            assert!(Instant::now() < deadline, "clock worker stalled");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn injected_wake_observes_published_tick_without_the_clock_lock() -> GuiResult<()> {
        // This callback reads the actual clock state through a non-owning edge;
        // it cannot create a cycle or keep a stopped worker's Shared alive.
        let observed = Arc::new(OnceLock::<Weak<Shared>>::new());
        let callback_state = observed.clone();
        let (wake, wakes) = mpsc::channel();
        let target = WakeHandle::from_callback(move || {
            let shared = callback_state
                .get()
                .expect("the test registers Shared before requesting a tick")
                .upgrade()
                .expect("the running clock retains Shared through its callback");
            let state = shared
                .state
                .try_lock()
                .expect("wake delivery must release the clock mutex first");

            let published = (
                state.generation,
                state.requested,
                state.retry_at.is_some(),
                state.stopping,
            );

            drop(state);

            assert!(
                wake.send(published).is_ok(),
                "the receiver remains alive until clock shutdown is observed"
            );
        });
        // SAFETY: The unnamed auto-reset event is owned by StopEvent and its
        // worker clone; both keep it live throughout the wait and signal calls.
        let signal = Arc::new(StopEvent(unsafe {
            CreateEventW(ptr::null(), 0, 0, ptr::null())
        }));

        if signal.0.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let worker_signal = signal.clone();
        let clock = CompositorClock::start(target, move |stop| {
            // SAFETY: start retains its cancellation handle until this callback
            // returns; worker_signal retains the other event until worker exit.
            unsafe {
                WaitForMultipleObjects(
                    2,
                    [stop, worker_signal.0].as_ptr(),
                    0,
                    NATIVE_WAIT_WATCHDOG_MS,
                )
            }
        })?;
        assert!(observed.set(Arc::downgrade(&clock.shared)).is_ok());
        let mut ticket = None;
        assert!(!clock.frame_ready(&mut ticket));

        // SAFETY: signal retains this live kernel event throughout the call.
        if unsafe { SetEvent(signal.0) } == 0 {
            return Err(io::Error::last_os_error().into());
        }

        assert_eq!(
            wakes.recv_timeout(SHUTDOWN_TIMEOUT)?,
            (1, false, false, false)
        );

        assert!(clock.frame_ready(&mut ticket));
        drop(clock);
        // No external sender exists: real worker teardown releases the injected
        // callback. Checking readiness for the retained ticket must not publish another tick.
        assert_eq!(wakes.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        Ok(())
    }

    #[test]
    fn clock_shares_ticks_retains_permits_and_parks_when_idle() {
        // SAFETY: An unnamed auto-reset event has no preconditions; the
        // `StopEvent` and its worker clone keep it open while either uses it.
        let signal = Arc::new(StopEvent(unsafe {
            CreateEventW(ptr::null(), 0, 0, ptr::null())
        }));
        assert!(!signal.0.is_null());
        let worker_signal = signal.clone();
        let (started, waits) = mpsc::channel();
        let clock = CompositorClock::start(WakeHandle::from_callback(|| {}), move |stop| {
            started.send(()).unwrap();
            // SAFETY: `start` keeps `stop` open until this callback returns,
            // and `worker_signal` keeps the test's event open.
            unsafe { WaitForMultipleObjects(2, [stop, worker_signal.0].as_ptr(), 0, 2000) }
        })
        .unwrap();
        assert!(waits.recv_timeout(Duration::from_millis(20)).is_err());
        let mut first = None;
        let mut second = None;

        for _ in 0..100 {
            assert!(!clock.frame_ready(&mut first));
            assert!(!clock.frame_ready(&mut second));
        }

        waits.recv_timeout(Duration::from_secs(1)).unwrap();
        // SAFETY: `signal` keeps its event handle open.
        unsafe { SetEvent(signal.0) };
        until(|| clock.frame_ready(&mut first));
        assert!(clock.frame_ready(&mut second));
        // Rechecking a permit must not consume it or arm another native wait.
        assert!(clock.frame_ready(&mut first));
        assert!(waits.recv_timeout(Duration::from_millis(20)).is_err());
        first = None; // Presentation consumes only this window's permit.
        assert!(!clock.frame_ready(&mut first));
        waits.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(clock.frame_ready(&mut second));
        let start = Instant::now();
        drop(clock); // Cancel the still-blocked native wait.
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn unavailable_clock_falls_back_without_spinning_and_recovers_on_demand() {
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_calls = calls.clone();
        let clock = CompositorClock::start(WakeHandle::from_callback(|| {}), move |_| {
            if worker_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                WAIT_TIMEOUT
            } else {
                WAIT_OBJECT_0 + 1
            }
        })
        .unwrap();
        let mut ticket = None;
        assert!(!clock.frame_ready(&mut ticket));
        until(|| !clock.available());

        for _ in 0..100 {
            assert!(clock.frame_ready(&mut ticket));
        }

        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // Advance the retry deadline without a real one-second test delay.
        clock.shared.state.lock().unwrap().retry_at = Some(Instant::now());
        assert!(clock.frame_ready(&mut ticket));
        until(|| clock.available());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    fn assert_clock_shutdown(clock: CompositorClock) -> GuiResult<()> {
        let shared = Arc::downgrade(&clock.shared);

        // SAFETY: The clock owns its live stop event throughout capture; its
        // destructor runs only after both independent duplicates are returned.
        let exit = unsafe {
            WorkerExit::capture(
                clock
                    .thread
                    .as_ref()
                    .expect("a newly constructed clock owns its worker until Drop"),
                clock.shared.stop.0,
            )?
        };

        exit.assert_shutdown(|| drop(clock));

        assert!(
            shared.upgrade().is_none(),
            "neither the owner nor its stopped worker may retain Shared"
        );

        Ok(())
    }

    #[test]
    fn idle_drop_terminates_worker_without_requesting_a_native_wait() -> GuiResult<()> {
        let (entered, waits) = mpsc::channel();
        // The callback owns the only sender. After real worker teardown, a
        // disconnected empty channel proves the callback was never invoked.
        let clock = CompositorClock::start(WakeHandle::from_callback(|| {}), move |_| {
            assert!(entered.send(()).is_ok(), "the test receiver remains alive");
            WAIT_TIMEOUT
        })?;
        assert_clock_shutdown(clock)?;
        assert_eq!(waits.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        Ok(())
    }

    #[test]
    fn requested_drop_cancels_native_wait_and_terminates_worker() -> GuiResult<()> {
        let (entered, waits) = mpsc::channel();
        let (completed, results) = mpsc::channel();
        let clock = CompositorClock::start(WakeHandle::from_callback(|| {}), move |stop| {
            assert!(entered.send(()).is_ok(), "the test receiver remains alive");
            // SAFETY: start supplies its owned, live stop event and retains it
            // until this callback returns and the actual worker is joined.
            let result = unsafe { WaitForSingleObject(stop, NATIVE_WAIT_WATCHDOG_MS) };

            assert!(
                completed.send(result).is_ok(),
                "the result receiver remains alive until shutdown is checked"
            );

            result
        })?;
        let mut ticket = None;
        assert!(!clock.frame_ready(&mut ticket));
        waits.recv_timeout(SHUTDOWN_TIMEOUT)?;
        // Entry precedes the native call, so the worker need not yet be blocked.
        // The real manual-reset event retains cancellation across that race.
        assert_clock_shutdown(clock)?;
        assert_eq!(results.try_recv()?, WAIT_OBJECT_0);
        assert_eq!(results.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        Ok(())
    }

    // The real export ticks only where the system provides it (Windows 11) and
    // a compositor runs, which a hermetic test run cannot rely on. It needs no
    // window: the clock is process-wide.
    #[test]
    #[ignore = "requires the Windows 11 compositor-clock export and a desktop session"]
    fn native_export_ticks_and_shuts_down() -> GuiResult<()> {
        let clock = CompositorClock::new(WakeHandle::from_callback(|| {}))?.ok_or_else(|| {
            io::Error::other("this test requires the Windows compositor-clock export")
        })?;

        assert!(
            clock._library.is_some(),
            "a native compositor clock owns its loaded export library"
        );

        let mut ticket = None;
        assert!(!clock.frame_ready(&mut ticket));
        until(|| clock.frame_ready(&mut ticket));

        assert!(
            clock.available(),
            "native clock must tick without timer fallback"
        );

        // Reuse actual Drop/thread/stop/Weak observations after a real export
        // tick. Independent renderer/import references can keep dcomp.dll loaded;
        // neither this test nor its source-order audit proves physical unmapping.
        assert_clock_shutdown(clock)?;
        Ok(())
    }
}
