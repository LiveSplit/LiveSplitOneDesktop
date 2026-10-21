//! Shared process facility for platform-selected browser launch commands.
//!
//! The caller owns URL validation, command selection and user-visible errors.
//! One URL argument is passed unchanged; no shell or child supervision is added.

use std::{io, process};

pub fn open_with(command: &str, url: &str) -> io::Result<()> {
    process::Command::new(command).arg(url).spawn().map(|_| ())
}
