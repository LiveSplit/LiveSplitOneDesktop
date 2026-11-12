//! The native Win32 windowing backend, and the Win32 window token every build
//! shares.
//!
//! `handle` owns the borrowed Win32 window token that popup ownership carries.
//! It compiles on every host because popup requests observe handles there too;
//! only Windows code interprets them.
//!
//! The remaining modules are the experimental Win32 backend, compiled only
//! when the build script selects `win32_backend` (the `win32` feature on
//! Windows). It implements the contract in `platform::windowing` directly on
//! the Win32 API: the message loop (`event_loop`, waiting in `wait`, cross-
//! thread wakes in `wake`), the windows (`window`, their class in `class`,
//! their styles in `style`, their messages in `procedure`), mouse input
//! (`pointer`, `modifiers`) and the chrome theme (`theme`). It owns native windows and their messages only; window
//! management, routing and focus policy stay in the runner, and presentation
//! stays in `platform::windows`, which reaches these windows through their
//! HWNDs.
//!
//! Keyboard and input-method messages are not translated yet, so the backend
//! delivers mouse input only. It needs Windows 10 version 1607 or later, the first with per-window
//! DPI functions.

mod handle;

pub(crate) use handle::{WindowHandle, borrowed_window_handle};

#[cfg(win32_backend)]
mod class;
#[cfg(win32_backend)]
mod cursor;
#[cfg(win32_backend)]
pub(crate) mod desktop_test;
#[cfg(win32_backend)]
mod event_loop;
#[cfg(win32_backend)]
mod modifiers;
#[cfg(win32_backend)]
mod pointer;
#[cfg(win32_backend)]
mod procedure;
#[cfg(win32_backend)]
mod style;
#[cfg(win32_backend)]
mod theme;
#[cfg(win32_backend)]
mod wait;
#[cfg(win32_backend)]
mod wake;
#[cfg(win32_backend)]
mod window;

#[cfg(win32_backend)]
pub(crate) use event_loop::{EventLoop, OwnedDisplay, run};
#[cfg(win32_backend)]
pub(crate) use window::NativeWindow;
