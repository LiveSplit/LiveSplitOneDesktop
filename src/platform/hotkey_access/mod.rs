//! Native hotkey privacy guidance and explicitly requested permission access.
//!
//! These adapters own no windows or saved bindings. Callers resolve the supplied
//! labels, keep requests on the UI thread and retry hooks outside hotkey locks.
//! None of these operations belongs on a frame or keyboard callback path.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unrestricted;

#[cfg(target_os = "macos")]
pub use macos::{request, settings_help};
#[cfg(not(target_os = "macos"))]
pub use unrestricted::{request, settings_help};
