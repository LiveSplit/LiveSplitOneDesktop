//! Native text editor selection for retained windows.
//!
//! A native text editor edits a focused field's text in the platform's own
//! text system, from the body geometry and value the field publishes. Hosts
//! consume that focus lease and never call the widget tree from a native
//! responder callback. Backends without one keep the retained engine, and
//! the build script's `native_text` capability must match this selection.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Host, SUPPORTED};

#[cfg(not(target_os = "macos"))]
mod portable;
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::{Host, SUPPORTED};
