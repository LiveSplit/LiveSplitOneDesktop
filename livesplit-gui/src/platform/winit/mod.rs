//! The winit windowing backend.
//!
//! This module owns the conversion of winit's event types into the types in
//! [`crate::input`], the [`NativeWindow`] implementing the backend contract in
//! `platform::windowing`, and the hidden test window applications' desktop
//! tests use. Everything outside the backend receives only the GUI's types, so a native
//! backend can produce the same events and handles without winit. It
//! deliberately does not own event routing, admission or window management;
//! those still live in the runner and move here as the backend boundary grows.

pub(crate) mod definition;
#[cfg(target_os = "windows")]
pub(crate) mod desktop_test;
pub(crate) mod event_loop;
pub(crate) mod handler;
pub(crate) mod input;
pub(crate) mod native_window;
pub(crate) mod window;

#[cfg(all(test, target_os = "windows"))]
pub(crate) use event_loop::run_on_test_thread;
pub(crate) use event_loop::{EventLoop, OwnedDisplay, run};
pub(crate) use native_window::NativeWindow;
#[cfg(any(target_os = "macos", all(test, target_os = "windows")))]
pub(crate) use native_window::WeakNativeWindow;
