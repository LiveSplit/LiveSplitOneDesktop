//! The winit windowing backend's translation into the GUI's own vocabulary.
//!
//! This module owns the conversion of winit's event types into the types in
//! [`crate::input`]. Everything outside the backend receives only the GUI's
//! types, so a native backend can produce the same events without winit. It
//! deliberately does not own event routing, admission or window management;
//! those still live in the runner and move here as the backend boundary grows.

pub(crate) mod input;
