//! Native backend selection, independent of application and widget state.
//!
//! Backends own native resources and OS policy. Rendering delegates through the
//! lower presentation contracts; window and popup facades select native operations
//! and shared geometry. Callers preserve each backend's UI-thread/teardown contracts.

pub(crate) mod input;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
pub(crate) mod pacing;
pub(crate) mod popup;
mod popup_definition;
mod popup_role;
#[cfg(not(target_os = "windows"))]
mod portable;
pub(crate) mod preferences;
#[cfg(not(target_os = "windows"))]
pub(crate) mod softbuffer;
mod win32;
pub(crate) mod window;
mod window_alpha;
mod window_geometry;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[cfg(not(target_os = "windows"))]
use portable::frame_scheduler as pacing_backend;
#[cfg(target_os = "windows")]
use windows::frame_scheduler as pacing_backend;

#[cfg(not(target_os = "windows"))]
use portable::popup as popup_backend;
#[cfg(target_os = "windows")]
use windows::popup as popup_backend;

#[cfg(not(target_os = "windows"))]
use portable::window as window_backend;
#[cfg(target_os = "windows")]
use windows::window as window_backend;

#[cfg(target_os = "linux")]
use linux::preferences as preferences_backend;
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
use portable::preferences as preferences_backend;
#[cfg(target_os = "windows")]
use windows::preferences as preferences_backend;

#[cfg(not(target_os = "windows"))]
pub(crate) use softbuffer::{RenderContext, WindowPresenter as Presenter};
#[cfg(target_os = "windows")]
pub(crate) use windows::present::{RenderContext, WindowPresenter as Presenter};
