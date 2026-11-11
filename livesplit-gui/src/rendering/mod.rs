//! Stable rendering entry points over a target-selected concrete backend.
//!
//! Backends own resources, creation policy, pacing and recovery. This module only
//! delegates through the lower static contracts, so runtime callers need neither
//! native types nor trait imports. Re-exporting the actual types preserves their
//! layout and destruction order without a wrapper, vtable or callback allocation.
//! Callers keep operations on the window's UI thread and honor frame admission.

use crate::platform::backend::NativeWindow;
use crate::{
    GuiResult,
    graphics::Canvas,
    presentation::{ContextBackend, PresenterBackend, SurfaceOptions},
    wake::WakeHandle,
};
use winit::{event_loop::OwnedDisplayHandle, window::WindowAttributes};

pub(crate) use crate::platform::{Presenter, RenderContext};

impl RenderContext {
    /// Select native facilities for this UI thread and retain its originating wake.
    pub(crate) fn new(
        display: OwnedDisplayHandle,
        hardware_acceleration: bool,
        wake: WakeHandle,
    ) -> Self {
        <Self as ContextBackend>::new(display, hardware_acceleration, wake)
    }

    /// Apply presentation requirements before creating the window, retaining its
    /// other attributes and the selected backend's native fallback compatibility.
    pub(crate) fn window_attributes(&self, attributes: WindowAttributes) -> WindowAttributes {
        <Self as ContextBackend>::window_attributes(self, attributes)
    }

    /// Attach presentation to a window while retaining shared resources needed
    /// after this context drops. Alpha/composition capabilities belong to the backend.
    pub(crate) fn create_presenter(
        &self,
        window: NativeWindow,
        options: SurfaceOptions,
    ) -> GuiResult<Presenter> {
        <Self as ContextBackend>::create_presenter(self, window, options)
    }
}

impl Presenter {
    /// Whether native notifications currently pace frames instead of deadlines.
    pub(crate) fn is_frame_paced(&self) -> bool {
        <Self as PresenterBackend>::is_frame_paced(self)
    }

    /// Whether a native material behind the window shows through
    /// transparent pixels right now.
    pub(crate) fn reveals_material(&self) -> bool {
        <Self as PresenterBackend>::reveals_material(self)
    }

    /// Nonblocking admission that retains a native permit until presentation.
    pub(crate) fn frame_ready(&mut self) -> GuiResult<bool> {
        <Self as PresenterBackend>::frame_ready(self)
    }

    /// Validate physical dimensions and resize once per change. The caller skips
    /// drawing zero-sized surfaces; native errors retain the backend's recovery policy.
    pub(crate) fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        <Self as PresenterBackend>::resize(self, width, height)
    }

    /// Draw at most once and present, preserving the result through native recovery.
    /// Application drawing errors propagate without triggering fallback or replay.
    pub(crate) fn render<T>(&mut self, draw: impl FnOnce(&Canvas) -> GuiResult<T>) -> GuiResult<T> {
        <Self as PresenterBackend>::render(self, draw)
    }
}
