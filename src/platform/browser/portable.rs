//! Non-Windows process-based browser launching for existing link callers.
//!
//! Callers validate URLs and own error reporting. Launching uses one URL argument
//! and leaves the child process detached; this module owns no window,
//! process supervision or application state. macOS keeps its distinct opener.

use std::{io, process};

pub fn open(url: &str) -> io::Result<()> {
    let command = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };

    process::Command::new(command).arg(url).spawn().map(|_| ())
}
