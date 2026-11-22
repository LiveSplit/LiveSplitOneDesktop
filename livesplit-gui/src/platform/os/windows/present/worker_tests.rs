//! Post-shutdown observations of real Windows presentation workers in tests.
//!
//! Independent kernel handles keep termination and cancellation observable without
//! keeping the worker's Shared owner alive or consuming its JoinHandle. Callers
//! supply live handles and drop the actual worker before inspecting the result.
//! This does not instrument join invocation or prove original-handle closure,
//! native presentation resource release, or DLL unloading.

use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, OwnedHandle, RawHandle},
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};

// Allow scheduler delays on a busy test host while remaining shorter than the
// native wait watchdog. This is an assertion after Drop returns, not a way to
// interrupt a stuck destructor, and it is never a frame-pacing interval.
pub(crate) const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
// A missed cancellation must return a timeout rather than look like success.
// Five seconds deliberately exceeds the shutdown responsiveness allowance.
pub(crate) const NATIVE_WAIT_WATCHDOG_MS: u32 = 5_000;

pub(crate) struct WorkerExit {
    thread: OwnedHandle,
    stop: OwnedHandle,
}

impl WorkerExit {
    /// Duplicates the worker's thread and manual-reset cancellation event.
    ///
    /// # Safety
    /// `stop` must be a live, duplicable event handle for the duration of this
    /// call. Its owner must not close it concurrently. The caller retains its
    /// original ownership; this value closes only the independent duplicates.
    pub(crate) unsafe fn capture(thread: &JoinHandle<()>, stop: RawHandle) -> io::Result<Self> {
        let thread = thread.as_handle().try_clone_to_owned()?;
        // SAFETY: The caller guarantees that the event remains valid throughout
        // this borrow and duplication. No borrowed handle escapes this call.
        let stop = unsafe { BorrowedHandle::borrow_raw(stop) }.try_clone_to_owned()?;
        Ok(Self { thread, stop })
    }

    /// Runs the real destructor and checks its externally observable completion.
    ///
    /// The duplicates never signal cancellation themselves. A zero-time thread
    /// wait after Drop detects incomplete teardown without waiting on its behalf.
    #[track_caller]
    pub(crate) fn assert_shutdown(self, shutdown: impl FnOnce()) {
        let start = Instant::now();
        shutdown();

        assert!(
            start.elapsed() < SHUTDOWN_TIMEOUT,
            "worker shutdown exceeded its responsiveness allowance"
        );

        // SAFETY: This value exclusively owns both duplicate handles, which
        // remain open throughout these zero-time kernel state observations.
        unsafe {
            assert_eq!(
                WaitForSingleObject(self.thread.as_raw_handle(), 0),
                WAIT_OBJECT_0,
                "worker thread must have terminated before Drop returns"
            );

            assert_eq!(
                WaitForSingleObject(self.stop.as_raw_handle(), 0),
                WAIT_OBJECT_0,
                "Drop must signal the manual-reset cancellation event"
            );
        }
    }
}
