//! Runtime deadline publication and per-window presentation/caret timing.
//!
//! Native presenters retain swap-chain permits and shared compositor readiness;
//! this module never waits for either or draws content. The UI thread supplies
//! current presentation observations and retains the startup wake guard returned
//! by the backend. Deadline selection borrows its inputs without storing window
//! snapshots, and animation time is sampled only after the caller admits a frame.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use winit::event_loop::ControlFlow;

use crate::{
    FrameRequest,
    platform::pacing::{FrameWakeScheduler, frame_control_flow},
};

#[cfg(test)]
mod tests;

// A synthetic clock is only a fallback for platforms without native pacing or
// while the Windows compositor clock is unavailable. Both GPU and native
// software presentation otherwise follow display/compositor readiness.
pub(crate) const SOFTWARE_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 60);

const CARET_BLINK_VISIBLE_SECONDS: f32 = 0.6;
const CARET_BLINK_HIDDEN_SECONDS: f32 = 0.5;
// Keep the existing one-millisecond floor so f32 period rounding cannot leave a
// caret wake at the current instant and spin the event loop without visible work.
const MIN_CARET_TOGGLE_SECONDS: f32 = 0.001;

/// Owns the backend deadline worker; its field position in the runner fixes its
/// drop order. Native admission and compositor ticks remain separate wake sources;
/// a timer here schedules only real content/caret work or software fallback.
pub(crate) struct FrameClock {
    scheduler: FrameWakeScheduler,
}

impl FrameClock {
    pub(crate) fn new(scheduler: FrameWakeScheduler) -> Self {
        Self { scheduler }
    }

    /// Return control flow only after publishing the earliest deadline. Windows
    /// needs its worker during nested move/resize loops and must not also arm a
    /// winit timer; portable backends retain their own WaitUntil policy.
    pub(crate) fn control_flow(&self, deadlines: impl Iterator<Item = Instant>) -> ControlFlow {
        publish_deadline(deadlines, |deadline| self.scheduler.schedule(deadline))
    }

    /// Deferred popup focus has already been queued by the caller. Preserve its
    /// immediate worker wake without adding a persistent animation deadline.
    pub(crate) fn defer_update(&self, now: Instant) {
        self.scheduler.schedule(Some(now));
    }

    /// Real content work remains independent of animation suspension. Native
    /// pacing contributes no timer deadline; software and caret timing still
    /// compete with the content's own deadline by the common merge contract.
    pub(crate) fn window_deadline(
        content: FrameRequest,
        animation: Option<Instant>,
        caret: Option<Instant>,
    ) -> Option<Instant> {
        content
            .merge(FrameRequest::deadline(animation))
            .merge(FrameRequest::deadline(caret))
            .deadline
    }

    /// The caller has already obtained native admission. Idle content must not
    /// sample the animation clock, and no timestamp may be captured before that
    /// admission wait has completed. The clock callback is inlined, never stored.
    pub(crate) fn animation_time(
        animation: bool,
        now: impl FnOnce() -> Instant,
    ) -> Option<Instant> {
        animation.then(now)
    }
}

// Keep publication and selected control flow in one operation. The injected
// effect allows deadline/disarming checks without a worker or native event loop;
// production supplies its concrete scheduler through an inlined callback.
fn publish_deadline(
    deadlines: impl Iterator<Item = Instant>,
    schedule: impl FnOnce(Option<Instant>),
) -> ControlFlow {
    let next_deadline = deadlines.min();
    schedule(next_deadline);
    frame_control_flow(next_deadline)
}

/// Timing that belongs to one ordinary or popup window. Completion writes record
/// an Ok presenter Result, including recovery that queued another native redraw;
/// they are not proof of native presentation. Only the completion path updates
/// history, and resetting caret phase deliberately retains the last drawn value.
pub(crate) struct WindowFrameClock {
    // Timestamp and caret history describe the same completed frame. Publishing
    // one stamp prevents a new timestamp from being paired with an old caret.
    last_rendered: Option<RenderedFrame>,
    caret_blink_reset: Instant,
}

struct RenderedFrame {
    at: Instant,
    caret_visible: bool,
}

impl WindowFrameClock {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            last_rendered: None,
            caret_blink_reset: now,
        }
    }

    /// Record an Ok presenter Result after dirty acknowledgment and completion
    /// clock sampling. This is bookkeeping, not certification of native delivery.
    pub(crate) fn record_rendered_frame(&mut self, at: Instant, caret_visible: bool) {
        self.last_rendered = Some(RenderedFrame { at, caret_visible });
    }

    pub(crate) fn last_presented_at(&self) -> Option<Instant> {
        self.last_rendered.as_ref().map(|frame| frame.at)
    }

    pub(crate) fn last_rendered_caret_visible(&self) -> Option<bool> {
        self.last_rendered.as_ref().map(|frame| frame.caret_visible)
    }

    pub(crate) fn animation_deadline(
        &self,
        animation: bool,
        can_render: impl FnOnce() -> bool,
        pending: &Cell<bool>,
        is_frame_paced: impl FnOnce() -> bool,
        now: Instant,
    ) -> Option<Instant> {
        animation_deadline(
            animation,
            can_render,
            pending,
            is_frame_paced,
            self.last_presented_at(),
            now,
        )
    }

    pub(crate) fn reset_caret_blink(&mut self, now: Instant) {
        self.caret_blink_reset = now;
    }

    pub(crate) fn caret_is_visible_at(&self, now: Instant) -> bool {
        let cycle = CARET_BLINK_VISIBLE_SECONDS + CARET_BLINK_HIDDEN_SECONDS;
        let elapsed = now.duration_since(self.caret_blink_reset).as_secs_f32() % cycle;
        elapsed < CARET_BLINK_VISIBLE_SECONDS
    }

    pub(crate) fn next_caret_toggle_at(&self, now: Instant) -> Instant {
        let cycle = CARET_BLINK_VISIBLE_SECONDS + CARET_BLINK_HIDDEN_SECONDS;
        let elapsed = now.duration_since(self.caret_blink_reset).as_secs_f32() % cycle;
        let remaining = if elapsed < CARET_BLINK_VISIBLE_SECONDS {
            CARET_BLINK_VISIBLE_SECONDS - elapsed
        } else {
            cycle - elapsed
        };
        now + Duration::from_secs_f32(remaining.max(MIN_CARET_TOGGLE_SECONDS))
    }

    pub(crate) fn caret_changed_at(&self, now: Instant) -> bool {
        self.last_rendered_caret_visible()
            .is_some_and(|last| last != self.caret_is_visible_at(now))
    }
}

pub(crate) fn animation_deadline(
    animation: bool,
    can_render: impl FnOnce() -> bool,
    pending: &Cell<bool>,
    is_frame_paced: impl FnOnce() -> bool,
    last_presented_at: Option<Instant>,
    now: Instant,
) -> Option<Instant> {
    // A software redraw already queued in winit needs no second timer wake.
    // Rescheduling a past deadline until WM_PAINT runs would flood the event
    // queue and can starve the very redraw that advances this clock.
    (animation && can_render() && !pending.get() && !is_frame_paced())
        .then(|| last_presented_at.map_or(now, |last| last + SOFTWARE_FRAME_INTERVAL))
}
