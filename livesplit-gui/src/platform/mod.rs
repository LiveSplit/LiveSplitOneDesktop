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
#[path = "os/portable/accessibility.rs"]
pub(crate) mod accessibility;
#[cfg(win32_backend)]
pub(crate) use windowing::win32::accessibility;
pub(crate) mod controls;
pub(crate) mod desktop;
pub(crate) mod input;
pub(crate) mod os;
pub(crate) mod presentation;
pub(crate) mod window;
pub(crate) mod windowing;
pub(crate) mod words;

// Both backends satisfy the same native runner contract. Win32 also supplies
// a borrowed popup token that is classified on every target.
#[cfg(win32_backend)]
pub(crate) use windowing::win32 as backend;
#[cfg(winit_backend)]
pub(crate) use windowing::winit as backend;

// One arm applies on every target (the first whose predicate holds), so
// adding a platform cannot select two backends or none.
cfg_select! {
    target_os = "windows" => {
        use self::os::windows::{
            frame_scheduler as pacing_backend, popup as popup_backend,
            preferences as preferences_backend, window as window_backend,
        };
        pub(crate) use self::os::windows::present::{RenderContext, WindowPresenter as Presenter};
    }
    target_os = "linux" => {
        use self::os::linux::{
            frame_scheduler as pacing_backend, popup as popup_backend,
            preferences as preferences_backend, window as window_backend,
        };
        pub(crate) use self::os::linux::present::{RenderContext, WindowPresenter as Presenter};
    }
    target_os = "macos" => {
        use self::os::macos::{
            frame_scheduler as pacing_backend, popup as popup_backend,
            preferences as preferences_backend, window as window_backend,
        };
        pub(crate) use self::os::macos::present::{RenderContext, WindowPresenter as Presenter};
    }
    _ => {
        use self::os::portable::{
            frame_scheduler as pacing_backend, preferences as preferences_backend,
            window as window_backend,
        };
        // Keep the previous raw-protocol policy on other targets without
        // duplicating it.
        #[path = "os/linux/popup.rs"]
        mod popup_backend;
        pub(crate) use self::presentation::softbuffer::{RenderContext, WindowPresenter as Presenter};
    }
}
