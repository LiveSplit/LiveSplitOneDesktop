//! Presentation protocols shared by the rendering facade and concrete backends.
//!
//! Owns the static backend contracts, callback ordering and value/error lifetimes,
//! not native resources, backend selection or runtime state. Callers keep native
//! work on its owning UI thread, supply the actual operations and retain their
//! platform-specific recovery policy.
//! Keeping these contracts below both callers avoids a backend-to-facade dependency.

use crate::platform::backend::NativeWindow;
use crate::{
    GuiResult,
    graphics::{Canvas, text::TextAntialiasing},
    wake::WakeHandle,
};
use winit::{event_loop::OwnedDisplayHandle, window::WindowAttributes};

pub(crate) mod backend_replacement;
#[cfg(target_os = "windows")]
pub(crate) mod gpu_recovery;

/// UI-thread resource sharing and creation policy for the selected native backend.
///
/// The concrete implementation owns any shared device/display/clock. Presenters
/// retain the resources they need independently of this context's lifetime. The
/// facade uses this static contract without wrapping or exposing native state.
pub(crate) trait ContextBackend: Sized {
    type Presenter: PresenterBackend;

    /// Select available native facilities once, honoring the hardware preference
    /// where supported. Retain the originating wake target for any later worker.
    fn new(display: OwnedDisplayHandle, hardware_acceleration: bool, wake: WakeHandle) -> Self;

    /// Apply presentation's creation-time requirements, preserving the caller's
    /// other options. Call before creating the window subsequently presented into.
    fn window_attributes(&self, attributes: WindowAttributes) -> WindowAttributes;

    /// Attach presentation to a UI-thread window with `options`. Their
    /// platform-specific meanings and fallback policy belong to the backend.
    fn create_presenter(
        &self,
        window: NativeWindow,
        options: SurfaceOptions,
    ) -> GuiResult<Self::Presenter>;
}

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
    fn render<T>(&mut self, draw: impl FnOnce(&Canvas) -> GuiResult<T>) -> GuiResult<T>;
}
