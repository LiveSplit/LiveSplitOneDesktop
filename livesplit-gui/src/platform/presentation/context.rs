//! Creates presenters from the selected native display and window. Callers
//! negotiate creation requirements before creating a native surface and
//! retain its owner until the presenter has released its resources.

use crate::{
    GuiResult, WakeHandle,
    platform::{
        backend::{NativeWindow, OwnedDisplay},
        windowing::SurfaceRequirements,
    },
    presentation::contracts::{PresenterBackend, SurfaceOptions},
};

/// UI-thread resource sharing and creation policy for the selected native backend.
///
/// The concrete implementation owns any shared device/display/clock. Presenters
/// retain the resources they need independently of this context's lifetime. The
/// facade uses this static contract without wrapping or exposing native state.
pub(crate) trait ContextBackend: Sized {
    type Presenter: PresenterBackend;

    /// Select available native facilities once, honoring the hardware preference
    /// where supported. Retain the originating wake target for any later worker.
    fn new(display: OwnedDisplay, hardware_acceleration: bool, wake: WakeHandle) -> Self;

    /// What presentation needs from a window at creation, because it cannot be
    /// changed afterwards. Ask before creating the window presented into.
    fn surface_requirements(&self) -> SurfaceRequirements;

    /// Attach presentation to a UI-thread window with `options`. Their
    /// platform-specific meanings and fallback policy belong to the backend.
    fn create_presenter(
        &self,
        window: NativeWindow,
        options: SurfaceOptions,
    ) -> GuiResult<Self::Presenter>;
}
