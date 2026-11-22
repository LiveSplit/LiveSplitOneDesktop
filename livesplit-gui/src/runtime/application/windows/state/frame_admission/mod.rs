//! Window dirty-frame admission, renderability and redraw coalescing.
//!
//! Native window/presenter observations and redraw posting come from the caller;
//! this module owns no window, native permit, timer, drawing or render completion.
//! Callers keep state on the UI thread and supply the same window/presenter for
//! an attempt. Observations remain lazy and run at most once, in the documented
//! short-circuit order. In particular, admission never acknowledges or clears a
//! dirty frame; only WindowState's render-success path does that. An Ok render
//! result is not proof of native presentation: fallback may have posted a retry.

use crate::runtime::application::windows::state::GuiResult;
use std::cell::Cell;

#[cfg(test)]
mod tests;

pub(crate) fn request_redraw(pending: &Cell<bool>, request: impl FnOnce()) {
    // Once a frame is dirty, further input only updates the state that the
    // next frame will draw. In particular, after a redraw was deferred for
    // native frame readiness, avoid invalidating WM_PAINT at mouse poll
    // rate: queue_ready_redraw will post it when another frame is admitted.
    if !pending.replace(true) {
        request();
    }
}

pub(crate) fn can_render(
    size: (u32, u32),
    occluded: bool,
    minimized: impl FnOnce() -> Option<bool>,
) -> bool {
    size.0 != 0 && size.1 != 0 && !occluded && minimized() != Some(true)
}

pub(crate) fn begin_redraw(
    pending: &Cell<bool>,
    can_render: impl FnOnce() -> bool,
    frame_ready: impl FnOnce() -> GuiResult<bool>,
) -> GuiResult<bool> {
    // OS/input redraws must use the same gate as animations. Retain dirty
    // state while waiting, so many input events coalesce into one fresh frame.
    pending.set(true);
    Ok(can_render() && frame_ready()?)
}

pub(crate) fn queue_ready_redraw(
    pending: &Cell<bool>,
    can_render: impl FnOnce() -> bool,
    frame_ready: impl FnOnce() -> GuiResult<bool>,
    request: impl FnOnce(),
) -> GuiResult<()> {
    if pending.get() && can_render() && frame_ready()? {
        request();
    }

    Ok(())
}
