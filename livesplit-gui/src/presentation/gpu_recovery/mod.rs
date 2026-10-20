//! GPU facade drawing, presentation-result and recovery control flow.
//!
//! The facade supplies native operations on its UI-thread receiver. This module
//! owns only the drawn value/error phase, never a backend, window, native resource
//! or render-completion acknowledgment. Callbacks run at most once, in protocol
//! order; the GPU borrow ends before recovery can replace it. Receivers are opaque
//! borrowed caller values, not a shared context service. Keep recovery on the same
//! facade, and preserve its diagnostics/native replacement inside the callback.

use std::error::Error;

use crate::GuiResult;

#[cfg(test)]
mod tests;

/// Drawing succeeded; only native presentation can still require recovery.
/// Owning both failure payloads keeps their lifetime independent of the GPU borrow.
pub(crate) enum DrawnFrame<T> {
    Presented(T),
    PresentationFailed { value: T, error: Box<dyn Error> },
}

pub(crate) fn draw_and_present<G, T>(
    gpu: &mut G,
    draw: impl FnOnce(&mut G) -> GuiResult<T>,
    present: impl FnOnce(&mut G) -> GuiResult<()>,
) -> GuiResult<DrawnFrame<T>> {
    // Propagate application drawing errors unchanged. Only a native
    // presentation failure should switch backends, and a FnOnce draw
    // callback must never be replayed after it changed application state.
    let value = draw(gpu)?;

    match present(gpu) {
        Ok(()) => Ok(DrawnFrame::Presented(value)),
        Err(error) => Ok(DrawnFrame::PresentationFailed { value, error }),
    }
}

pub(crate) fn finish_frame<C, T>(
    receiver: &mut C,
    frame: DrawnFrame<T>,
    recover: impl FnOnce(&mut C, &(dyn Error + 'static)) -> GuiResult<()>,
    request: impl FnOnce(&C),
) -> GuiResult<T> {
    match frame {
        DrawnFrame::Presented(value) => Ok(value),
        DrawnFrame::PresentationFailed { value, error } => {
            {
                // Nest the native error's scope inside the drawn value's
                // scope. Keep the error alive through posting, but drop it
                // before the value if recovery returns an error or unwinds.
                let presentation_error = error;
                recover(receiver, presentation_error.as_ref())?;
                request(receiver);
            }

            Ok(value)
        }
    }
}

/// Some is the GPU's answer, passed through as is. None continues into the
/// facade's software branch, after recovery and after the native error is dropped.
pub(crate) fn recover_readiness<C>(
    receiver: &mut C,
    readiness: GuiResult<bool>,
    recover: impl FnOnce(&mut C, &(dyn Error + 'static)) -> GuiResult<()>,
) -> GuiResult<Option<bool>> {
    match readiness {
        Ok(ready) => Ok(Some(ready)),
        Err(error) => {
            recover(receiver, error.as_ref())?;
            Ok(None)
        }
    }
}

pub(crate) fn recover_resize<C>(
    receiver: &mut C,
    resized: GuiResult<()>,
    recover: impl FnOnce(&mut C, &(dyn Error + 'static)) -> GuiResult<()>,
) -> GuiResult<()> {
    if let Err(error) = resized {
        recover(receiver, error.as_ref())?;
    }

    Ok(())
}
