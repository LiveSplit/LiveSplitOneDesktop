//! Windows presentation resources, styles and demand-driven native waiters.
//!
//! The context selects native presenters and handles recovery; the leaf modules
//! own native implementation details. Callers retain their windows, keep COM/graphics
//! access on the UI thread and supply an owned wake target to each native worker.

mod bitmap;
pub(crate) mod compositor_clock;
mod context;
#[cfg(test)]
pub(crate) use context::run_presentation_lifecycle;

// Each graphics backend has its own GPU presenter; the rest of this module
// names the selected one `gpu`.
#[cfg(direct2d_backend)]
pub(crate) mod d2d;
#[cfg(skia_backend)]
pub(crate) mod d3d;
mod frame_admission;
mod frame_wait;
pub(crate) mod software;
mod styles;
#[cfg(test)]
mod worker_tests;

pub(crate) use crate::platform::os::windows::handle::window_hwnd;
use crate::{graphics::text::TextAntialiasing, presentation::contracts::SurfaceOptions};
#[cfg(test)]
pub(crate) use bitmap::WindowBitmap;
pub(crate) use context::{Presenter as WindowPresenter, RenderContext};
#[cfg(direct2d_backend)]
pub(crate) use d2d as gpu;
#[cfg(skia_backend)]
pub(crate) use d3d as gpu;

/// Two flip-sequential buffers allow drawing while DWM owns the preceding frame.
const BUFFER_COUNT: u32 = 2;

/// ClearType needs the final background behind each glyph. The window owns
/// this choice so switching between GPU and software preserves its text.
fn uses_subpixel_text(options: SurfaceOptions) -> bool {
    !options.transparent && options.text_antialiasing == TextAntialiasing::Subpixel
}
