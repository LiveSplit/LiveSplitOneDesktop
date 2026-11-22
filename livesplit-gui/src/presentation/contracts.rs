//! Defines the portable frame and surface contracts. Admission and recovery
//! preserve one draw per submission and the lifetime of the borrowed canvas.

use crate::{
    GuiResult,
    graphics::{Canvas, text::TextAntialiasing},
};

/// How a window's surface is presented.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SurfaceOptions {
    /// Select native composition with per-pixel alpha.
    pub(crate) transparent: bool,
    /// Retain pixel alpha where the surface supports it.
    pub(crate) preserve_alpha: bool,
    /// The window's text antialiasing preference; backends that cannot honor
    /// subpixel text, and transparent surfaces, use grayscale.
    pub(crate) text_antialiasing: TextAntialiasing,
}

/// Per-window presentation without dynamic dispatch or ownership of widget state.
///
/// All operations remain on the window's UI thread. Native resources must be
/// released before the retained window. The generic drawing method deliberately
/// keeps this contract static: no boxing a callback or making a second pixel copy.
pub(crate) trait PresenterBackend: Sized {
    /// Whether native notifications currently pace frames instead of deadlines.
    fn is_frame_paced(&self) -> bool;

    /// Whether a native material installed behind the window shows through
    /// this presenter's transparent pixels right now.
    fn reveals_material(&self) -> bool;

    /// Nonblocking frame admission. Repeated calls retain an acquired permit until
    /// presentation; an unpaced presenter is immediately ready.
    fn frame_ready(&mut self) -> GuiResult<bool>;

    /// Validate and record physical dimensions before native resize/recovery.
    /// Duplicate dimensions do no work; callers skip drawing at zero dimensions.
    fn resize(&mut self, width: u32, height: u32) -> GuiResult<()>;

    /// Draw at most once into the current surface and present it. Drawing errors
    /// propagate unchanged. Native recovery may post a later redraw, but must
    /// preserve the drawn result and never replay the single-use callback.
    fn render_frame<T>(&mut self, draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>) -> GuiResult<T>;
}
