//! Reporting a repeated operation's failures once per run of them.
//!
//! This module owns only the decision whether a failure is worth reporting;
//! callers write the diagnostic (`diagnostics::report`). It lives in the Win32
//! backend because only the backend's own operations repeat this way; move it
//! to a shared layer when another one needs it.

use std::cell::Cell;

/// Tells when a repeated operation's failure is worth reporting: when a run of
/// failures starts, not on every repetition of it.
///
/// Some operations repeat on every key press or window move (placing the
/// input method at the caret, popups following their anchor). A failure that
/// lasts, for example while the display configuration changes, would
/// otherwise write a diagnostic per repetition, flooding stderr and slowing
/// the very interaction that repeats. Keep one per operation and owner; the
/// first failure after a success is reported again, so a recurring problem
/// stays visible. Not shared between threads (`Cell`).
#[derive(Debug, Default)]
pub(crate) struct FailureRun {
    failing: Cell<bool>,
}

impl FailureRun {
    /// Record a failure. True when it starts a run (the operation had not
    /// failed since it last succeeded), so the caller should report it.
    pub(crate) fn failed(&self) -> bool {
        !self.failing.replace(true)
    }

    /// Record a success, ending any run of failures.
    pub(crate) fn succeeded(&self) {
        self.failing.set(false);
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::windowing::win32::event_loop::failure_run::FailureRun;

    #[test]
    fn failure_runs_are_reported_once_until_the_operation_succeeds() {
        let run = FailureRun::default();

        assert!(run.failed());
        assert!(!run.failed());
        assert!(!run.failed());

        run.succeeded();
        run.succeeded();
        assert!(run.failed());
    }
}
