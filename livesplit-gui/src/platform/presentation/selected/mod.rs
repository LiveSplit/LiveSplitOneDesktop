//! Stable rendering entry points over a target-selected concrete backend.
//!
//! Backends own resources, creation policy, pacing and recovery. This module only
//! delegates through the lower static contracts, so runtime callers need neither
//! native types nor trait imports. Re-exporting the actual types preserves their
//! layout and destruction order without a wrapper, vtable or callback allocation.
//! Callers keep operations on the window's UI thread and honor frame admission.

use crate::{
    GuiResult,
    graphics::Canvas,
    host::wake::WakeHandle,
    platform::{
        backend::{NativeWindow, OwnedDisplay},
        presentation::context::ContextBackend,
        windowing::SurfaceRequirements,
    },
    presentation::contracts::{PresenterBackend, SurfaceOptions},
};

pub(crate) use crate::platform::{Presenter, RenderContext};

impl RenderContext {
    /// Select native facilities for this UI thread and retain its originating wake.
    pub(crate) fn new(
        display: OwnedDisplay,
        hardware_acceleration: bool,
        wake: WakeHandle,
    ) -> Self {
        <Self as ContextBackend>::new(display, hardware_acceleration, wake)
    }

    /// What the selected presentation backend needs from a window at creation.
    pub(crate) fn surface_requirements(&self) -> SurfaceRequirements {
        <Self as ContextBackend>::surface_requirements(self)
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
    pub(crate) fn render_frame<T>(
        &mut self,
        draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>,
    ) -> GuiResult<T> {
        <Self as PresenterBackend>::render_frame(self, draw)
    }
}
