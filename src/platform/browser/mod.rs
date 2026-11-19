//! Native browser association and launcher completion. Callers validate web
//! URLs and own the UI that receives a failure. Background callers always
//! await delivery. Dialogs also accept a synchronous shell result on Windows.

/// Pending delivery of one native launch outcome to its originating window.
pub type LaunchTask = livesplit_gui::BackgroundTask<std::io::Result<()>>;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub use linux::open;
#[cfg(target_os = "macos")]
pub use macos::open;
#[cfg(not(target_os = "windows"))]
pub use portable::open_from_dialog;
#[cfg(target_os = "windows")]
pub use windows::{open, open_from_dialog};
