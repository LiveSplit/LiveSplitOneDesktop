//! The winit windowing backend.
//!
//! This module owns the conversion of winit's event types into the types in
//! [`crate::interaction::events`], the [`NativeWindow`] implementing the backend contract in
//! `platform::windowing`, and the hidden test window applications' desktop
//! tests use. Everything outside the backend receives only the GUI's types, so a native
//! backend can produce the same events and handles without winit. It
//! deliberately does not own event routing, admission or window management;
//! those still live in the runner and move here as the backend boundary grows.

pub(crate) mod accessibility;
pub(crate) mod definition;
pub(crate) mod event_loop;
pub(crate) mod handler;
pub(crate) mod input;
pub(crate) mod native_window;
mod text_drag;
pub(crate) mod window;
mod x11_popup_input;

pub(crate) use event_loop::{EventLoop, OwnedDisplay, run};
pub(crate) use native_window::{NativeWindow, WeakNativeWindow};
