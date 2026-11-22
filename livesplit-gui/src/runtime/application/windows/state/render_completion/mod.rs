//! Acknowledgment of a successful per-window presenter Result.
//!
//! This module owns the Result/dirty/clock/history ordering, not drawing, frame
//! admission, native presentation or resource lifetime. Callers supply one window's
//! UI-thread state and a completion clock sampled only after dirty is cleared.
//! A successful Result can follow recovery that posted another native redraw;
//! acknowledging it does not certify that native presentation succeeded.

use crate::runtime::application::{frame_clock::WindowFrameClock, windows::state::GuiResult};
use std::{cell::Cell, time::Instant};

#[cfg(test)]
mod tests;

pub(crate) fn finish<T>(
    rendered: GuiResult<T>,
    pending: &Cell<bool>,
    timing: &mut WindowFrameClock,
    caret_visible: bool,
    now: impl FnOnce() -> Instant,
) -> GuiResult<T> {
    // Keep the Result boundary and all acknowledgment writes together: an error
    // must retain both dirty and history state without sampling the clock. On
    // success, clear dirty before that sample and record the caret drawn earlier,
    // rather than re-sampling a blink state that may have changed during drawing.
    let result = rendered?;
    pending.set(false);
    timing.record_rendered_frame(now(), caret_visible);
    Ok(result)
}
