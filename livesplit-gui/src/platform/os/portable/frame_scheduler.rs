//! Portable no-op deadline scheduler, without a native worker or wake ownership.
//!
//! The runner owns deadline selection and still supplies winit's WaitUntil. This
//! type owns no resources or callbacks; callers keep winit's control flow
//! and fallback timing rather than adding a second wake source.

use crate::host::wake::WakeHandle;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct FrameWakeScheduler;

/// Keep the unused wake alive in the caller's startup scope, without a worker.
///
/// The returned guard must live until the startup function returns. Dropping a
/// common constructor argument here would shorten the
/// originating proxy's lifetime even though the scheduler itself needs no wake.
pub(crate) fn start_frame_wake_scheduler(
    wake: WakeHandle,
) -> (FrameWakeScheduler, Option<WakeHandle>) {
    (FrameWakeScheduler::new(), Some(wake))
}

/// Keep actual deadlines in the event loop without a second worker/timer wake
/// source.
pub(crate) fn frame_wait_deadline(next_deadline: Option<Instant>) -> Option<Instant> {
    // The Linux scheduler deliberately has no worker. Keep deadlines in
    // the event loop so software animation, caret blinking and tooltip delays still
    // advance while the pointer is idle, without adding another wake source.
    next_deadline
}

impl FrameWakeScheduler {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn schedule(&self, _deadline: Option<Instant>) {}
}
