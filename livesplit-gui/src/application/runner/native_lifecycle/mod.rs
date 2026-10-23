//! Native lifecycle delivery outside content borrows and native callbacks.
//!
//! The backend owns delivery and the native termination exchange. This module
//! advances application permission only at existing reconciliation boundaries;
//! it owns neither confirmation policy nor a polling timer. Once permission is
//! granted, release native surfaces before replying and never recreate them.

use crate::{
    application::{
        Application, GuiResult, PendingQuit, QuitDecision, QuitReason, QuitResponse, Runner,
    },
    platform::application::Request,
};
use winit::event_loop::ActiveEventLoop;

#[cfg(test)]
mod tests;

/// One application permission workflow, independent of the native reply's lifetime.
#[derive(Default)]
pub enum QuitFlow {
    #[default]
    Idle,
    Deferred(PendingQuit),
    Decided(QuitDecision),
    Terminating,
}

impl QuitFlow {
    /// Start only while idle. A deferred or authorized quit cannot start another
    /// workflow; the native producer independently coalesces duplicate events.
    pub fn request(&mut self, request: impl FnOnce() -> QuitResponse) {
        if matches!(self, Self::Idle) {
            *self = match request() {
                QuitResponse::Allowed => Self::Decided(QuitDecision::Allowed),
                QuitResponse::Cancelled => Self::Decided(QuitDecision::Cancelled),
                QuitResponse::Deferred(pending) => Self::Deferred(pending),
            };
        }
    }

    /// Observe after application work. Each decision is returned once; allowing
    /// termination permanently forbids recreating windows in this runtime.
    pub fn take_decision(&mut self) -> Option<QuitDecision> {
        let decision = match self {
            Self::Deferred(pending) => pending.decision()?,
            Self::Decided(decision) => *decision,
            Self::Idle | Self::Terminating => return None,
        };
        *self = match decision {
            QuitDecision::Allowed => Self::Terminating,
            QuitDecision::Cancelled => Self::Idle,
        };
        Some(decision)
    }

    /// Permission was delivered and only native termination/teardown may follow.
    pub fn terminating(&self) -> bool {
        matches!(self, Self::Terminating)
    }
}

impl<A: Application> Runner<A> {
    /// Return an explicit reopen intent for activation after reconciliation.
    pub fn deliver_native_requests(&mut self, event_loop: &dyn ActiveEventLoop) -> GuiResult<bool> {
        let requests = self.native_application.take_requests();
        if self.native_quit.terminating() {
            return Ok(false);
        }

        if requests.iter().any(|request| {
            matches!(
                request,
                Request::Quit | Request::OpenFiles(_) | Request::Menu(_)
            )
        }) {
            // A native request may replace content or open a confirmation. Use
            // the normal close protocol first; a pending popup opening must not
            // capture focus back from the new workflow.
            drop(self.popup_commands.drain());
            self.popups.dismiss_all();
            self.sync_popup(event_loop)?;
        }

        let mut reopen = false;
        for request in requests {
            match request {
                Request::Quit => self
                    .native_quit
                    .request(|| self.app.on_quit_requested(QuitReason::Application)),
                Request::OpenFiles(paths) => self.app.on_open_files(paths),
                Request::Reopen => reopen = true,
                Request::Menu(command) => self.app.on_menu_command(command),
            }
        }
        Ok(reopen)
    }

    /// True prevents window creation after authorization, even while AppKit's
    /// asynchronous reply is still waiting for the current callback to return.
    pub fn finish_native_quit(&mut self) -> bool {
        match self.native_quit.take_decision() {
            Some(QuitDecision::Allowed) => {
                // Application permission follows its own save/cleanup workflow.
                // Release the framework's descendant/owner resources too: native
                // termination need not return through Rust destructors.
                self.release_surfaces();
                self.native_application.reply_to_termination(true);
            }
            Some(QuitDecision::Cancelled) => self.native_application.reply_to_termination(false),
            None => {}
        }
        self.native_quit.terminating()
    }
}
