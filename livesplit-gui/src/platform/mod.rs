//! Native backend selection, independent of application and widget state.
//!
//! Backends own native resources and OS policy. Rendering delegates through the
//! lower presentation contracts; window and popup facades select native operations
//! and shared geometry. Callers preserve each backend's UI-thread/teardown contracts.
//!
//! The windowing backend is chosen at compile time by the build script's
//! `winit_backend` / `win32_backend` cfg (Win32 on Windows, winit elsewhere) and
//! named `backend` here, so the rest of the crate never names it directly.

#[cfg(winit_backend)]
#[path = "portable/accessibility.rs"]
pub(crate) mod accessibility;
#[cfg(win32_backend)]
pub(crate) use win32::accessibility;
pub mod application;
pub(crate) mod file_chooser;
pub(crate) mod input;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
pub(crate) mod pacing;
pub(crate) mod popup;
mod popup_definition;
mod popup_placement;
mod popup_role;
#[cfg(not(target_os = "windows"))]
mod portable;
pub(crate) mod preferences;
pub(crate) mod scroll;
#[cfg(not(target_os = "windows"))]
pub(crate) mod softbuffer;
pub(crate) mod switch;
pub(crate) mod text_editor;
pub(crate) mod win32;
pub(crate) mod window;
mod window_alpha;
mod window_geometry;
pub(crate) mod windowing;
#[cfg(target_os = "windows")]
pub(crate) mod windows;
#[cfg(winit_backend)]
pub(crate) mod winit;
pub(crate) mod words;

// The windowing backend, selected at compile time (see `windowing` and the
// build script).
#[cfg(win32_backend)]
pub(crate) use self::win32 as backend;
#[cfg(winit_backend)]
pub(crate) use self::winit as backend;

// One arm applies on every target (the first whose predicate holds), so
// adding a platform cannot select two backends or none.
cfg_select! {
    target_os = "windows" => {
        use windows::{
            frame_scheduler as pacing_backend, popup as popup_backend,
            preferences as preferences_backend, window as window_backend,
        };
        pub(crate) use windows::present::{RenderContext, WindowPresenter as Presenter};
    }
    target_os = "linux" => {
        use linux::{
            frame_scheduler as pacing_backend, popup as popup_backend,
            preferences as preferences_backend, window as window_backend,
        };
        pub(crate) use linux::present::{RenderContext, WindowPresenter as Presenter};
    }
    target_os = "macos" => {
        use macos::{
            frame_scheduler as pacing_backend, popup as popup_backend,
            preferences as preferences_backend, window as window_backend,
        };
        pub(crate) use macos::present::{RenderContext, WindowPresenter as Presenter};
    }
    _ => {
        use portable::{
            frame_scheduler as pacing_backend, preferences as preferences_backend,
            window as window_backend,
        };
        // Keep the previous raw-protocol policy on other targets without
        // duplicating it.
        #[path = "linux/popup.rs"]
        mod popup_backend;
        pub(crate) use softbuffer::{RenderContext, WindowPresenter as Presenter};
    }
}
