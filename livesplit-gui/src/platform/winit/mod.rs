//! The winit windowing backend's translation into the GUI's own vocabulary.
//!
//! This module owns the conversion of winit's event types into the types in
//! [`crate::input`], the [`crate::Window`] handle content receives around a
//! winit window, and the hidden test window applications' desktop tests use.
//! Everything outside the backend receives only the GUI's types, so a native
//! backend can produce the same events and handles without winit. It
//! deliberately does not own event routing, admission or window management;
//! those still live in the runner and move here as the backend boundary grows.

pub(crate) mod definition;
#[cfg(target_os = "windows")]
pub(crate) mod desktop_test;
pub(crate) mod input;
pub(crate) mod window;
