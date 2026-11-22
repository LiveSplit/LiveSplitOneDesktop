//! Backend selection for native switch controls over retained toggles.
//!
//! A retained window owns one host. Toggles publish their painted tracks after
//! each frame; the host never borrows the widget tree. Backends without a
//! native switch keep the toggle's own painted track.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Host, SUPPORTED, track_size};

#[cfg(not(target_os = "macos"))]
mod portable;
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::{Host, SUPPORTED, track_size};
