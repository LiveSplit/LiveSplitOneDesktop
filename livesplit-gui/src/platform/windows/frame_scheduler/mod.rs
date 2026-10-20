//! Windows deadline-wake worker and its synchronization/shutdown contract.
//!
//! The runner owns this value and supplies deadlines; it does not admit native
//! presentation frames. The worker publishes no UI state and only wakes the event
//! loop. Drop signals shutdown, notifies the worker and joins it. Callers preserve
//! originating-wake ownership and drop/join ordering on the UI thread.

use crate::wake::WakeHandle;
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::Instant,
};
use winit::event_loop::ControlFlow;

#[cfg(test)]
mod tests;

#[derive(Default)]
struct FrameWakeState {
    next_deadline: Option<Instant>,
    shutdown: bool,
}

pub(crate) struct FrameWakeScheduler {
    shared: Arc<(Mutex<FrameWakeState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

/// Move the originating wake into the worker; no caller-side retention is needed.
pub(crate) fn start_frame_wake_scheduler(
    wake: WakeHandle,
) -> (FrameWakeScheduler, Option<WakeHandle>) {
    (FrameWakeScheduler::new(wake), None)
}

/// Select event-loop waiting after the caller has scheduled its deadline worker.
pub(crate) fn frame_control_flow(_next_deadline: Option<Instant>) -> ControlFlow {
    // Windows uses a worker to wake its nested move/resize loop as well as
    // the main event loop. Do not arm a duplicate winit timer there; native
    // frame notifications are separate waits, never timer deadlines.
    ControlFlow::Wait
}

// FrameClock selects deadlines above this backend; the worker remains only a
// timer-wake source. Swap-chain admission and shared compositor ticks keep their
// independent native waits and must never be replaced by these deadlines.
impl FrameWakeScheduler {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        // Keep the originating proxy owned by this worker. A private callback
        // boundary lets shutdown tests exercise the actual thread without a
        // native event loop; it does not change how production wakes are routed.
        Self::start(move || wake.wake())
    }

    fn start(wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new((Mutex::new(FrameWakeState::default()), Condvar::new()));
        let thread_shared = shared.clone();
        let thread = thread::spawn(move || {
            let (lock, cvar) = &*thread_shared;
            let mut state = lock.lock().unwrap();

            loop {
                if state.shutdown {
                    break;
                }

                let Some(deadline) = state.next_deadline else {
                    state = cvar.wait(state).unwrap();
                    continue;
                };

                let now = Instant::now();

                if now >= deadline {
                    state.next_deadline = None;
                    drop(state);
                    wake();
                    state = lock.lock().unwrap();
                    continue;
                }

                let timeout = deadline.saturating_duration_since(now);
                let (next_state, _) = cvar.wait_timeout(state, timeout).unwrap();
                state = next_state;
            }
        });

        Self {
            shared,
            thread: Some(thread),
        }
    }

    pub(crate) fn schedule(&self, deadline: Option<Instant>) {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap();

        if state.next_deadline != deadline {
            state.next_deadline = deadline;
            cvar.notify_one();
        }
    }
}

impl Drop for FrameWakeScheduler {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        {
            let mut state = lock.lock().unwrap();
            state.shutdown = true;
            state.next_deadline = None;
        }

        cvar.notify_one();

        if let Some(thread) = self.thread.take() {
            // A failed join means the worker already panicked and its panic hook ran.
            let _ = thread.join();
        }
    }
}
