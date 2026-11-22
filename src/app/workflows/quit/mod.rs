//! Application-wide quit admission through the existing Exit workflow.
//!
//! This adapter coalesces requests and observes their result; it does not own
//! confirmation UI, saves, native termination or event-loop scheduling. Only
//! workflow continuations retain completion authority, including across dialogs.

use crate::app::LiveSplitOne;
use livesplit_gui::{QuitDecision, QuitReason, QuitResponse, defer_quit};

#[cfg(test)]
mod tests;

impl LiveSplitOne {
    /// All quit origins share the same save/reset policy. A repeated request
    /// observes the outstanding decision instead of starting another workflow.
    /// Retrying after cancellation creates a fresh request against current state.
    pub fn request_quit(&mut self, _reason: QuitReason) -> QuitResponse {
        if self.main_window.is_none() {
            return QuitResponse::Allowed;
        }

        if let Some(pending) = &self.pending_quit
            && pending.decision().is_none()
        {
            return QuitResponse::Deferred(pending.clone());
        }

        let (pending, completion) = defer_quit();
        self.pending_quit = Some(pending.clone());
        self.begin_quit_workflow(completion);

        match pending.decision() {
            Some(QuitDecision::Allowed) => QuitResponse::Allowed,
            Some(QuitDecision::Cancelled) => QuitResponse::Cancelled,
            None => QuitResponse::Deferred(pending),
        }
    }
}
