//! Portable no-op deadline scheduler, without a native worker or wake ownership.
//!
//! The runner owns deadline selection and still supplies winit's WaitUntil. This
//! type owns no resources or callbacks; callers preserve the existing control-flow
//! and fallback timing rather than adding a second wake source.

use std::time::Instant;
use winit::event_loop::ControlFlow;

use crate::wake::WakeHandle;

#[derive(Default)]
pub(crate) struct FrameWakeScheduler;

/// Keep the unused wake in the caller's original startup scope, without a worker.
///
/// The returned guard must live until the startup function returns, as its former
/// local wake did. Dropping a common constructor argument here would shorten the
/// originating proxy's lifetime even though the scheduler itself needs no wake.
pub(crate) fn start_frame_wake_scheduler(
    wake: WakeHandle,
) -> (FrameWakeScheduler, Option<WakeHandle>) {
    (FrameWakeScheduler::new(), Some(wake))
}

/// Keep actual deadlines in winit without a second worker/timer wake source.
pub(crate) fn frame_control_flow(next_deadline: Option<Instant>) -> ControlFlow {
    // The Linux scheduler deliberately has no worker. Keep deadlines in
    // winit so software animation, caret blinking and tooltip delays still
    // advance while the pointer is idle, without adding another wake source.
    next_deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
}

impl FrameWakeScheduler {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn schedule(&self, _deadline: Option<Instant>) {}
}
