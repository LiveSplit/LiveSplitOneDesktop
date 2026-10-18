//! Non-Windows process-based browser launching for existing link callers.
//!
//! Callers validate URLs and own error reporting. Launching uses one URL argument
//! and retains the original detached-child behavior; this module owns no window,
//! process supervision or application state. macOS keeps its distinct opener.

pub(crate) fn open(url: &str) -> std::io::Result<()> {
    let command = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(command)
        .arg(url)
        .spawn()
        .map(|_| ())
}
