//! Application-wide quit admission through the existing Exit workflow.
//!
//! This adapter coalesces requests and observes their result; it does not own
//! confirmation UI, saves, native termination or event-loop scheduling. Only
//! workflow continuations retain completion authority, including across dialogs.

use crate::app::LiveSplitOne;
use livesplit_gui::{QuitDecision, QuitReason, QuitResponse, defer_quit};

use std::{cell::Cell, rc::Rc};

#[cfg(test)]
mod tests;

/// One UI-thread observation shared with the owner of the event loop. It
/// retains only the specific quit requested by Restart Now. A later ordinary
/// quit cannot turn a cancelled save or a dismissed question into a restart.
#[derive(Clone, Default)]
pub struct RestartAfterQuit(Rc<Cell<Option<QuitResponse>>>);

impl RestartAfterQuit {
    /// Consume the request once, after the event loop has returned successfully.
    pub fn take_approved(&self) -> bool {
        match self.0.take() {
            Some(QuitResponse::Allowed) => true,
            Some(QuitResponse::Deferred(pending)) => {
                pending.decision() == Some(QuitDecision::Allowed)
            }
            Some(QuitResponse::Cancelled) | None => false,
        }
    }
}

impl LiveSplitOne {
    pub fn request_restart(&mut self) {
        let quit = self.request_quit(QuitReason::Application);
        self.pending.restart.0.set(Some(quit));
    }

    /// All quit origins share the same save/reset policy. A repeated request
    /// observes the outstanding decision instead of starting another workflow.
    /// Retrying after cancellation creates a fresh request against current state.
    pub fn request_quit(&mut self, _reason: QuitReason) -> QuitResponse {
        if self.windows.main().is_none() {
            return QuitResponse::Allowed;
        }

        if let Some(pending) = &self.pending.quit
            && pending.decision().is_none()
        {
            return QuitResponse::Deferred(pending.clone());
        }

        let (pending, completion) = defer_quit();
        self.pending.quit = Some(pending.clone());
        self.begin_quit_workflow(completion);

        match pending.decision() {
            Some(QuitDecision::Allowed) => QuitResponse::Allowed,
            Some(QuitDecision::Cancelled) => QuitResponse::Cancelled,
            None => QuitResponse::Deferred(pending),
        }
    }
}
