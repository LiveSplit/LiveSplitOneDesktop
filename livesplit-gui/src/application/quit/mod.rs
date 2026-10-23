//! UI-thread quit decisions whose lifetime can span application confirmations.
//!
//! This protocol owns no windows, timers or native termination calls. A requester
//! retains the observation handle; application continuations retain completion
//! handles. Dropping the final uncompleted continuation cancels the request, so
//! dismissing a dialog or tearing down its owner cannot authorize termination.

use std::{cell::Cell, rc::Rc};

#[cfg(test)]
mod tests;

/// Why application-wide termination was requested. Closing an auxiliary window
/// remains a window-close operation, not an application quit request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitReason {
    WindowClose,
    Application,
}

/// A terminal decision. Once published, later completion or teardown cannot
/// replace it. Cancellation keeps the application and its event loop alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitDecision {
    Allowed,
    Cancelled,
}

/// Immediate authorization/cancellation, or an explicit pending observation.
/// A native requester must wait for a deferred decision before terminating.
#[derive(Clone, Debug)]
pub enum QuitResponse {
    Allowed,
    Cancelled,
    Deferred(PendingQuit),
}

/// Read-only observation of one request, confined to the application UI thread.
/// Observe after application callbacks; this handle does not schedule frames,
/// timers or polling. Holding it cannot keep application continuations alive.
#[derive(Clone, Debug)]
pub struct PendingQuit(Rc<Cell<Option<QuitDecision>>>);

impl PendingQuit {
    /// `None` means a continuation still owns the decision. A terminal value is
    /// retained for every observer, including observers created after completion.
    pub fn decision(&self) -> Option<QuitDecision> {
        self.0.get()
    }
}

/// Shared authority retained by alternative application continuations. Completion
/// is one-shot; the last uncompleted clone cancels. This UI-thread handle holds
/// only decision storage and cannot form a cycle through application content.
#[derive(Clone)]
pub struct QuitCompletion(Rc<Completion>);

struct Completion {
    decision: Rc<Cell<Option<QuitDecision>>>,
}

impl Completion {
    fn complete(&self, decision: QuitDecision) {
        if self.decision.get().is_none() {
            self.decision.set(Some(decision));
        }
    }
}

impl Drop for Completion {
    fn drop(&mut self) {
        self.complete(QuitDecision::Cancelled);
    }
}

impl QuitCompletion {
    /// Consume this continuation's authority, publishing only the first result.
    /// Other button/configuration clones may outlive it without changing the
    /// outcome. Complete permission only after all application cleanup succeeds.
    pub fn complete(self, decision: QuitDecision) {
        self.0.complete(decision);
    }
}

/// Allocate one pending quit exchange at an actual request, never during drawing
/// or idle processing. Retain completion only in continuations that can finish
/// the quit workflow; a stored observation must not prolong their lifetime.
pub fn defer_quit() -> (PendingQuit, QuitCompletion) {
    let decision = Rc::new(Cell::new(None));
    (
        PendingQuit(decision.clone()),
        QuitCompletion(Rc::new(Completion { decision })),
    )
}
