//! The native Win32 windowing backend, and the Win32 window token every build
//! shares.
//!
//! `handle` owns the borrowed Win32 window token that popup ownership carries.
//! It compiles on every host because popup requests observe handles there too;
//! only Windows code interprets them. The token owns no native resource:
//! callers keep the window it names valid on its UI thread, and copying it
//! keeps neither that window nor its owner alive.
//!
//! The remaining modules are the Win32 backend, the windowing backend on
//! Windows, compiled when the build script selects `win32_backend`. It
//! implements the contract in `platform::windowing` directly on
//! the Win32 API: the message loop (`event_loop`, waiting in `wait`, cross-
//! thread wakes in `wake`), the windows (`window`, their class in `class`,
//! their styles in `style`, their messages in `procedure`, their icons in
//! `icon`, popup placement in `placement`, their place after a DPI change in
//! `dpi_change`), input
//! (`pointer`, `keyboard`, `ime`, `modifiers`, precision touchpad scrolling
//! through DirectManipulation in `touchpad`) and the chrome theme
//! (`theme`). It owns native windows and their messages only; window
//! management, routing and focus policy stay in the runner, and presentation
//! stays in `platform::windows`, which reaches these windows through their
//! HWNDs.
//!
//! Keyboard translation, input methods, cursor mapping, icon loading and the
//! Windows 10 DPI correction are ported from winit's Windows backend (Apache License, Version 2.0); the
//! ported files identify their sources. The backend needs
//! Windows 10 version 1703 or later: it links
//! `SetProcessDpiAwarenessContext` and per-monitor DPI awareness version 2,
//! both new in that version, so the process does not start on earlier ones.
//! (Its per-window DPI functions and `ToUnicodeEx` keeping the keyboard
//! state arrived in version 1607.)

mod handle;

pub(crate) use handle::{WindowHandle, borrowed_window_handle};

#[cfg(win32_backend)]
pub(crate) mod accessibility;
#[cfg(win32_backend)]
mod class;
#[cfg(win32_backend)]
mod cursor;
#[cfg(win32_backend)]
pub(crate) mod desktop_test;
#[cfg(win32_backend)]
mod dpi_change;
#[cfg(win32_backend)]
mod event_loop;
#[cfg(win32_backend)]
mod failure_run;
#[cfg(win32_backend)]
mod icon;
#[cfg(win32_backend)]
mod ime;
#[cfg(win32_backend)]
mod keyboard;
#[cfg(win32_backend)]
mod modifiers;
#[cfg(win32_backend)]
mod placement;
#[cfg(win32_backend)]
mod pointer;
#[cfg(win32_backend)]
mod procedure;
#[cfg(win32_backend)]
mod style;
#[cfg(win32_backend)]
mod theme;
#[cfg(win32_backend)]
mod touchpad;
#[cfg(win32_backend)]
mod wait;
#[cfg(win32_backend)]
mod wake;
#[cfg(win32_backend)]
mod wheel;
#[cfg(win32_backend)]
mod window;

#[cfg(all(test, win32_backend))]
pub(crate) use event_loop::run_on_test_thread;
#[cfg(win32_backend)]
pub(crate) use event_loop::{EventLoop, OwnedDisplay, run};
#[cfg(win32_backend)]
pub(crate) use window::NativeWindow;
#[cfg(win32_backend)]
pub(crate) use window::WeakNativeWindow;
