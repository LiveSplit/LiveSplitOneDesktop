//! Shared technical diagnostics for the application and GUI facilities.
//!
//! User-facing errors and localization remain with the operation's caller. This
//! module has no mutable global configuration and never panics if stderr is
//! unavailable, including during resource teardown. Callers must exclude secrets
//! and supply enough operation context to make a diagnostic useful.

use std::{
    cell::Cell,
    fmt,
    io::{self, Write},
};

/// Write a technical diagnostic followed by a newline. Formatting is deferred
/// until the output is locked; no intermediate String or background task is used.
pub fn report(message: fmt::Arguments<'_>) {
    report_to(&mut io::stderr().lock(), message);
}

fn report_to(output: &mut impl Write, message: fmt::Arguments<'_>) {
    // Reporting an output failure to the same unavailable sink would recurse;
    // diagnostics must not turn an existing error or teardown into another panic.
    let _ = writeln!(output, "{message}");
}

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
    use super::*;

    #[test]
    fn diagnostics_preserve_context_and_tolerate_a_closed_output() {
        let mut output = Vec::new();

        report_to(
            &mut output,
            format_args!("operation: {}", io::ErrorKind::PermissionDenied),
        );

        assert_eq!(
            String::from_utf8(output).unwrap(),
            "operation: permission denied\n"
        );

        struct Closed;

        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        report_to(&mut Closed, format_args!("an existing failure"));
    }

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
