//! Windows presentation resources, styles and demand-driven native waiters.
//!
//! The context selects native presenters and handles recovery; the leaf modules
//! own native implementation details. Callers retain their windows, keep COM/Skia
//! access on the UI thread and supply an owned wake target to each native worker.

mod bitmap;
pub(crate) mod compositor_clock;
mod context;
pub(crate) mod d3d;
mod frame_admission;
mod frame_wait;
pub(crate) mod software;
mod styles;
#[cfg(test)]
mod worker_tests;

pub(crate) use crate::platform::windows::handle::window_hwnd;
pub(crate) use context::{Presenter as WindowPresenter, RenderContext};
