//! Shutdown observations of the real Windows deadline scheduler.
//!
//! These tests supply only the wake effect, retaining production state, timing,
//! synchronization and Drop. Independent thread handles and Weak references
//! observe termination without consuming the worker's JoinHandle. One scoped
//! observer temporarily retains Shared, releases it before the callback resumes,
//! and reports shutdown state. No test owns an event loop or native window;
//! these observations do not instrument join or certify native resource release.

use crate::{GuiResult, platform::os::windows::frame_scheduler::*};
use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle},
    panic,
    sync::mpsc,
    time::Duration,
};
use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};

// Give a busy test host scheduling allowance. The elapsed assertion runs only
// after Drop returns and cannot interrupt a destructor that is stuck in join.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
// A blocked fixture callback must eventually report failure rather than keep
// the actual scheduler's join blocked indefinitely. This exceeds the allowance.
const CALLBACK_WATCHDOG: Duration = Duration::from_secs(5);
// Keep demand well beyond the test/watchdog bounds: shutdown must cancel it
// instead of waiting for a real deadline. This is not a production timer period.
const FUTURE_DEADLINE: Duration = Duration::from_secs(60);

#[track_caller]
fn assert_scheduler_shutdown(scheduler: FrameWakeScheduler) -> GuiResult<()> {
    let shared = Arc::downgrade(&scheduler.shared);
    let worker = scheduler
        .thread
        .as_ref()
        .expect("a newly constructed scheduler owns its worker until Drop")
        .as_handle()
        .try_clone_to_owned()?;
    let start = Instant::now();
    drop(scheduler);

    assert!(
        start.elapsed() < SHUTDOWN_TIMEOUT,
        "scheduler shutdown stalled"
    );

    // SAFETY: The independent owned duplicate remains open throughout this
    // zero-time observation; it neither waits on behalf of Drop nor joins.
    assert_eq!(
        unsafe { WaitForSingleObject(worker.as_raw_handle(), 0) },
        WAIT_OBJECT_0,
        "the actual scheduler thread must terminate before Drop returns"
    );

    assert!(
        shared.upgrade().is_none(),
        "neither the scheduler nor its stopped worker may retain Shared"
    );

    Ok(())
}

#[test]
fn idle_shutdown_terminates_without_waking() -> GuiResult<()> {
    let (wake, wakes) = mpsc::channel();
    let scheduler = FrameWakeScheduler::start(move || {
        assert!(wake.send(()).is_ok(), "the test receiver remains alive");
    });
    assert_scheduler_shutdown(scheduler)?;
    assert_eq!(wakes.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    Ok(())
}

#[test]
fn pending_deadline_is_cancelled_without_waking() -> GuiResult<()> {
    let (wake, wakes) = mpsc::channel();
    let scheduler = FrameWakeScheduler::start(move || {
        assert!(wake.send(()).is_ok(), "the test receiver remains alive");
    });
    let deadline = Instant::now() + FUTURE_DEADLINE;
    scheduler.schedule(Some(deadline));

    assert_eq!(
        scheduler
            .shared
            .0
            .lock()
            .map_err(|error| io::Error::other(error.to_string()))?
            .next_deadline,
        Some(deadline)
    );

    // The assertion's temporary guard ends before Drop. Published demand does
    // not prove the worker had entered its timed Condvar wait before shutdown.
    assert_scheduler_shutdown(scheduler)?;
    assert_eq!(wakes.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    Ok(())
}

#[test]
fn active_wake_shutdown_clears_deadline_before_callback_release() -> GuiResult<()> {
    let (entered, entries) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (completed, results) = mpsc::channel();
    let scheduler = FrameWakeScheduler::start(move || {
        assert!(entered.send(()).is_ok(), "the test receiver remains alive");
        let result = released.recv_timeout(CALLBACK_WATCHDOG);

        assert!(
            completed.send(result).is_ok(),
            "the result receiver remains alive until shutdown is checked"
        );
    });
    scheduler.schedule(Some(Instant::now()));
    entries.recv_timeout(SHUTDOWN_TIMEOUT)?;
    // This must acquire the scheduler mutex while its callback awaits release.
    // A callback made under the mutex would instead hit the fixture watchdog.
    scheduler.schedule(Some(Instant::now() + FUTURE_DEADLINE));
    assert_eq!(results.try_recv(), Err(mpsc::TryRecvError::Empty));

    let shared = scheduler.shared.clone();
    let (watching, ready) = mpsc::channel();
    thread::scope(|scope| -> GuiResult<()> {
        let observer = scope.spawn(move || -> io::Result<()> {
            let (lock, changed) = &*shared;
            let state = lock
                .lock()
                .map_err(|error| io::Error::other(error.to_string()))?;
            // Send readiness under the same mutex: Drop cannot publish shutdown
            // until wait_timeout_while atomically registers and releases it.
            // The blocked worker callback cannot compete for this notification.
            watching.send(()).map_err(io::Error::other)?;
            let (state, _) = changed
                .wait_timeout_while(state, SHUTDOWN_TIMEOUT, |state| !state.shutdown)
                .map_err(|error| io::Error::other(error.to_string()))?;
            let shutdown = state.shutdown;
            let deadline = state.next_deadline;
            drop(state);
            drop(shared);

            if !shutdown {
                return Err(io::Error::other("shutdown observer timed out"));
            }

            if deadline.is_some() {
                return Err(io::Error::other("shutdown retained the pending deadline"));
            }

            // Only release the callback after this observer no longer owns
            // Shared, so the post-Drop Weak check observes real final release.
            release.send(()).map_err(io::Error::other)
        });
        let registered = ready.recv_timeout(SHUTDOWN_TIMEOUT);
        let shutdown = assert_scheduler_shutdown(scheduler);

        // Join even if either ordinary result failed. Preserve a typed panic
        // instead of letting production's ignored worker join hide fixture errors.
        let observation = match observer.join() {
            Ok(result) => result,
            Err(payload) => panic::resume_unwind(payload),
        };

        registered?;
        shutdown?;
        observation?;
        Ok(())
    })?;
    results.try_recv()??;
    assert_eq!(results.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    Ok(())
}
