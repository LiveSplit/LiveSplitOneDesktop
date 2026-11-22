//! Shared error vocabulary and technical diagnostics for the application and GUI facilities.
//!
//! User-facing errors and localization remain with the operation's caller. This
//! module has no mutable global configuration and never panics if stderr is
//! unavailable, including during resource teardown. Callers must exclude secrets
//! and supply enough operation context to make a diagnostic useful.

use std::{
    error::Error,
    fmt,
    io::{self, Write},
};

/// A GUI operation's value or original error, without requiring thread-safe errors.
///
/// UI-thread operations may return errors that cannot be sent between threads.
/// Keeping the boxed error unrestricted preserves that existing public contract.
pub type GuiResult<T> = Result<T, Box<dyn Error>>;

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
}
