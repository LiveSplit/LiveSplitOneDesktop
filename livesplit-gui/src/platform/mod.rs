//! Native backend selection, independent of application and widget state.
//!
//! Backends own native resources, creation policy and recovery behind the lower
//! presentation contracts. The rendering facade delegates to these concrete types;
//! callers preserve each backend's UI-thread and teardown contracts.

#[cfg(not(target_os = "windows"))]
pub(crate) mod softbuffer;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[cfg(not(target_os = "windows"))]
pub(crate) use softbuffer::{RenderContext, WindowPresenter as Presenter};
#[cfg(target_os = "windows")]
pub(crate) use windows::present::{RenderContext, WindowPresenter as Presenter};
