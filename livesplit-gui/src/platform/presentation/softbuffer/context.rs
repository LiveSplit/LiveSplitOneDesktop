//! Portable presentation context sharing and per-window surface construction.
//!
//! Owns lazy display initialization and the existing presenter slot, not native
//! pixel-format policy or raster buffers: the leaf softbuffer presenter owns those.
//! Callers keep access on the window's UI thread, preserve window/display lifetimes
//! and skip drawing zero-sized surfaces. No GPU or compositor pacing is selected.

use super as software;
use crate::{
    GuiResult,
    graphics::{Canvas, buffers::size::validate_size},
    host::wake::WakeHandle,
    platform::{
        backend::{NativeWindow, OwnedDisplay},
        presentation::context::ContextBackend,
        windowing::SurfaceRequirements,
    },
    presentation::{
        backend_replacement,
        contracts::{PresenterBackend, SurfaceOptions},
    },
};
use softbuffer::Context;
use std::{cell::RefCell, rc::Rc};

pub(crate) struct RenderContext {
    display: OwnedDisplay,
    // Keep software display creation lazy rather than requiring a connection
    // before any window needs presentation resources.
    software: Rc<RefCell<Option<Context<OwnedDisplay>>>>,
}

impl ContextBackend for RenderContext {
    type Presenter = Presenter;

    fn new(display: OwnedDisplay, hardware_acceleration: bool, wake: WakeHandle) -> Self {
        // This software backend supports neither GPU selection nor native frame pacing.
        let _ = (hardware_acceleration, wake);
        Self {
            display,
            software: Rc::new(RefCell::new(None)),
        }
    }

    fn surface_requirements(&self) -> SurfaceRequirements {
        // Software presentation has no creation-time requirements.
        SurfaceRequirements::default()
    }

    fn create_presenter(
        &self,
        window: NativeWindow,
        options: SurfaceOptions,
    ) -> GuiResult<Presenter> {
        // Skia draws grayscale text here, so the text preference has no effect.
        let _ = options.text_antialiasing;
        let SurfaceOptions {
            transparent,
            preserve_alpha,
            ..
        } = options;
        let mut presenter = Presenter {
            backend: None,
            window,
            display: self.display.clone(),
            software: self.software.clone(),
            transparent,
            preserve_alpha,
            size: (0, 0),
        };

        if presenter.backend.is_none() {
            presenter.use_software()?;
        }

        Ok(presenter)
    }
}

enum Backend {
    Software(software::Presenter),
}

pub(crate) struct Presenter {
    // Drop presentation resources before the final NativeWindow: the native
    // surface must not outlive the window to which it is attached.
    backend: Option<Backend>,
    window: NativeWindow,
    display: OwnedDisplay,
    software: Rc<RefCell<Option<Context<OwnedDisplay>>>>,
    transparent: bool,
    // Native softbuffer alpha is independent of Windows layered-window styling.
    // Retain it across backend fallback for timer backgrounds and popup corners.
    preserve_alpha: bool,
    size: (u32, u32),
}

impl Presenter {
    fn use_software(&mut self) -> GuiResult<()> {
        backend_replacement::replace(
            &mut self.backend,
            || {
                let software = {
                    let mut context = self.software.borrow_mut();

                    if context.is_none() {
                        *context = Some(Context::new(self.display.clone())?);
                    }

                    software::Presenter::new(
                        context.as_ref().unwrap(),
                        self.window.clone(),
                        self.transparent,
                        self.preserve_alpha,
                    )?
                };

                Ok(software)
            },
            |software| software.resize(self.size.0, self.size.1),
            Backend::Software,
        )?;
        Ok(())
    }
}

impl PresenterBackend for Presenter {
    fn is_frame_paced(&self) -> bool {
        false
    }

    /// Surfaces that keep pixel alpha (macOS popups) show the material.
    fn reveals_material(&self) -> bool {
        self.preserve_alpha
    }

    fn frame_ready(&mut self) -> GuiResult<bool> {
        Ok(true)
    }

    fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        validate_size(width, height)?;

        if self.size == (width, height) {
            return Ok(());
        }

        self.size = (width, height);

        match self.backend.as_mut().unwrap() {
            Backend::Software(software) => software.resize(width, height)?,
        }

        Ok(())
    }

    fn render_frame<T>(&mut self, draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>) -> GuiResult<T> {
        match self.backend.as_mut().unwrap() {
            Backend::Software(software) => software.render_frame(draw),
        }
    }
}
