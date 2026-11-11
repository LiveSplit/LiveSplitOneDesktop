//! Native backend selection, independent of application and widget state.
//!
//! Backends own native resources and OS policy. Rendering delegates through the
//! lower presentation contracts; window and popup facades select native operations
//! and shared geometry. Callers preserve each backend's UI-thread/teardown contracts.

pub mod application;
pub(crate) mod input;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
pub(crate) mod pacing;
pub(crate) mod popup;
mod popup_definition;
mod popup_role;
#[cfg(not(target_os = "windows"))]
mod portable;
pub(crate) mod preferences;
pub(crate) mod scroll;
#[cfg(not(target_os = "windows"))]
pub(crate) mod softbuffer;
pub(crate) mod switch;
pub(crate) mod text_editor;
mod win32;
pub(crate) mod window;
mod window_alpha;
mod window_geometry;
pub(crate) mod windowing;
#[cfg(target_os = "windows")]
pub(crate) mod windows;
pub(crate) mod winit;

// The windowing backend, selected at compile time (see `windowing`). winit is
// the only backend today.
pub(crate) use self::winit as backend;

#[cfg(target_os = "linux")]
use linux::{
    frame_scheduler as pacing_backend, popup as popup_backend, preferences as preferences_backend,
    window as window_backend,
};
#[cfg(target_os = "macos")]
use macos::{
    frame_scheduler as pacing_backend, popup as popup_backend, preferences as preferences_backend,
    window as window_backend,
};
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
use portable::{
    frame_scheduler as pacing_backend, preferences as preferences_backend, window as window_backend,
};
// Keep the previous raw-protocol policy on other targets without duplicating it.
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
#[path = "linux/popup.rs"]
mod popup_backend;
#[cfg(target_os = "windows")]
use windows::{
    frame_scheduler as pacing_backend, popup as popup_backend, preferences as preferences_backend,
    window as window_backend,
};

#[cfg(target_os = "linux")]
pub(crate) use linux::present::{RenderContext, WindowPresenter as Presenter};
#[cfg(target_os = "macos")]
pub(crate) use macos::present::{RenderContext, WindowPresenter as Presenter};
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(crate) use softbuffer::{RenderContext, WindowPresenter as Presenter};
#[cfg(target_os = "windows")]
pub(crate) use windows::present::{RenderContext, WindowPresenter as Presenter};
