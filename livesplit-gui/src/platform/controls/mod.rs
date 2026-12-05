//! Native controls that retained widgets can hand part of their work to:
//! scroll regions, switches and text editors. The widget publishes the
//! geometry the native control should occupy and the host mounts it there.
//! Each submodule selects its backend. A backend without the native control
//! keeps the widget's own painted version; one with it may leave that part
//! unpainted (the macOS text editor paints only the field's chrome and lets
//! the native view draw the text and caret).
//!
//! The private `metrics` module feeds the selected backend's native inputs
//! (its wheel policy and native switch track size) into the `Appearance` style
//! factories when a style is constructed, on the calling thread.

pub(crate) mod scroll_regions;
pub(crate) mod switch;
pub(crate) mod text_editor;

mod metrics;
#[cfg(native_text)]
pub(crate) use crate::platform::os::macos::document;
