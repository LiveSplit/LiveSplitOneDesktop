//! GPU presenters' retained frame-permit transitions around native backend
//! operations.
//!
//! The calling presenter owns the device, waiter, swap chain, surfaces and
//! native teardown.
//! This module only acquires/retains the presenter's admission flag and consumes
//! it before
//! presentation. Native callers remain on the UI thread and supply observations
//! from the same presenter. Callbacks run lazily, at most once and in order; no
//! native operation, retry, fallback, drawing or resource ownership lives here.

use crate::GuiResult;

#[cfg(test)]
mod tests;

pub(crate) fn acquire(
    acquired: &mut bool,
    check_device: impl FnOnce() -> GuiResult<()>,
    try_acquire: impl FnOnce() -> GuiResult<bool>,
) -> GuiResult<bool> {
    if !*acquired {
        // A healthy but occluded window can take arbitrarily long to signal.
        // Distinguish that from removal when the wait watchdog wakes us.
        check_device()?;
        *acquired = try_acquire()?;
    }

    Ok(*acquired)
}

/// Consume before entering native code: even an early native error or callback
/// unwind must not leave the old permit available for a later readiness probe.
pub(crate) fn present(
    acquired: &mut bool,
    present: impl FnOnce() -> GuiResult<()>,
) -> GuiResult<()> {
    *acquired = false;
    present()
}
