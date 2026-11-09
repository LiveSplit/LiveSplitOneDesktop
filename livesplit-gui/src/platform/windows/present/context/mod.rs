//! Windows presentation selection, shared resources and per-window GPU recovery.
//!
//! Widgets only ever see the graphics canvas; native leaf presenters own their actual
//! buffers. Keeping fallback here means a lost GPU never requires rebuilding UI
//! state. Callers create windows with this context's attributes, keep all access on
//! the UI thread and skip drawing minimized surfaces. Field order preserves native
//! resources before their retained window; this does not resolve parent teardown.

use crate::{
    GuiResult, diagnostics,
    graphics::Canvas,
    platform::windows::present::{compositor_clock, gpu, software},
    presentation::{
        ContextBackend, PresenterBackend, SurfaceOptions, backend_replacement, gpu_recovery,
    },
    render_primitives::size::validate_size,
    wake::WakeHandle,
};
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};
use winit::{
    event_loop::OwnedDisplayHandle,
    window::{Window, WindowAttributes},
};

#[cfg(test)]
mod tests;

pub(crate) struct RenderContext {
    // Lazy initialization lets a working GPU renderer run without requiring a
    // software display connection or allocating GDI resources for every window.
    software_clock: Rc<OnceCell<Option<Rc<compositor_clock::CompositorClock>>>>,
    gpu: Option<Rc<RefCell<gpu::Device>>>,
    // Retain the originating loop for every later window and fallback worker.
    wake: WakeHandle,
}

impl ContextBackend for RenderContext {
    type Presenter = Presenter;

    fn new(display: OwnedDisplayHandle, hardware_acceleration: bool, wake: WakeHandle) -> Self {
        let gpu = if !hardware_acceleration {
            // Decide before creating the device or any windows. Switching an
            // existing HWND would need native-style recovery, and releasing a
            // live device does not necessarily reclaim driver startup caches.
            diagnostics::report(format_args!(
                "[rendering] hardware acceleration disabled in settings; using software"
            ));
            None
        } else {
            match gpu::Device::new() {
                Ok(device) => Some(Rc::new(RefCell::new(device))),
                Err(error) => {
                    diagnostics::report(format_args!(
                        "[rendering] GPU initialization failed; using software: {error}"
                    ));
                    None
                }
            }
        };

        // Windows resources are created from HWND/device ownership, not this display token.
        let _ = display;
        Self {
            software_clock: Rc::new(OnceCell::new()),
            gpu,
            wake,
        }
    }

    fn window_attributes(&self, attributes: WindowAttributes) -> WindowAttributes {
        use winit::platform::windows::WindowAttributesWindows;
        // Set this before HWND creation so DWM does not allocate an unused
        // redirection bitmap. Recovery uses a layered bitmap because this
        // creation-time style cannot subsequently be removed from the HWND.
        // Winit stores platform options separately now. Preserve the owner,
        // taskbar and decoration options already supplied by the caller.
        let platform = attributes
            .platform
            .as_deref()
            .and_then(|platform| platform.cast_ref::<WindowAttributesWindows>())
            .cloned()
            .unwrap_or_default()
            .with_no_redirection_bitmap(self.gpu.is_some());
        attributes.with_platform_attributes(Box::new(platform))
    }

    fn create_presenter(
        &self,
        window: Rc<dyn Window>,
        options: SurfaceOptions,
    ) -> GuiResult<Presenter> {
        // Windows selects alpha handling from its native transparent-window contract.
        let _ = options.preserve_alpha;
        let transparent = options.transparent;
        let mut presenter = Presenter {
            backend: None,
            window,
            software_clock: self.software_clock.clone(),
            transparent,
            size: (0, 0),
            wake: self.wake.clone(),
        };

        if let Some(device) = &self.gpu {
            match gpu::Presenter::new(
                device.clone(),
                presenter.window.clone(),
                options,
                presenter.wake.clone(),
            ) {
                Ok(gpu) => {
                    diagnostics::report(format_args!(
                        "[rendering] {:?}: GPU / DirectComposition (alpha={transparent})",
                        presenter.window.id()
                    ));
                    presenter.backend = Some(Backend::Gpu(gpu));
                }
                Err(error) => diagnostics::report(format_args!(
                    "[rendering] {:?}: GPU window initialization failed: {error}",
                    presenter.window.id()
                )),
            }
        }

        if presenter.backend.is_none() {
            presenter.use_software()?;
        }

        Ok(presenter)
    }
}

enum Backend {
    Gpu(gpu::Presenter),
    Software(software::Presenter),
}

pub(crate) struct Presenter {
    // Drop presentation resources before the final Rc<dyn Window>: DXGI/DComp/GDI
    // resources must never outlive the HWND to which they are attached.
    backend: Option<Backend>,
    window: Rc<dyn Window>,
    software_clock: Rc<OnceCell<Option<Rc<compositor_clock::CompositorClock>>>>,
    transparent: bool,
    size: (u32, u32),
    // New fallback workers must retain this target even after the context drops.
    wake: WakeHandle,
}

impl Presenter {
    #[cfg(test)]
    pub(crate) fn is_gpu(&self) -> bool {
        matches!(self.backend, Some(Backend::Gpu(_)))
    }

    fn use_software(&mut self) -> GuiResult<()> {
        backend_replacement::replace(
            &mut self.backend,
            || {
                let software = {
                    // Initialize once, and only when a software window exists. Hardware
                    // rendering pays for neither a GDI context nor a software waiter.
                    let clock = self.software_clock.get_or_init(|| {
                        match compositor_clock::CompositorClock::new(self.wake.clone()) {
                            Ok(Some(clock)) => {
                                diagnostics::report(format_args!("[rendering] software pacing uses the Windows compositor clock"));
                                Some(Rc::new(clock))
                            }
                            Ok(None) => {
                                diagnostics::report(format_args!("[rendering] compositor clock API unavailable; using software timer"));
                                None
                            }
                            Err(error) => {
                                diagnostics::report(format_args!("[rendering] compositor clock initialization failed; using software timer: {error}"));
                                None
                            }
                        }
                    });
                    software::Presenter::new(self.window.clone(), self.transparent, clock.clone())?
                };

                Ok(software)
            },
            |software| software.resize(self.size.0, self.size.1),
            Backend::Software,
        )?;
        // The portable presenter logs its selected Wayland/opaque alpha policy
        // itself; Windows owns a separate native software implementation.
        diagnostics::report(format_args!(
            "[rendering] {:?}: native Windows software rendering (alpha={})",
            self.window.id(),
            self.transparent
        ));
        Ok(())
    }
}

impl PresenterBackend for Presenter {
    /// DirectComposition composites a transparent GPU surface over the
    /// window's acrylic. The software fallback's layered presentation does
    /// not, so its popups paint their own panel.
    fn reveals_material(&self) -> bool {
        self.transparent && matches!(self.backend, Some(Backend::Gpu(_)))
    }

    /// Native clocks may pace either rendering backend. A temporary software
    /// clock failure re-enables animation deadlines until the next successful
    /// probe; renderer selection itself does not change.
    fn is_frame_paced(&self) -> bool {
        match &self.backend {
            Some(Backend::Gpu(_)) => true,
            Some(Backend::Software(software)) => software.is_frame_paced(),
            None => false,
        }
    }

    /// Nonblocking admission for every natively paced frame, including input/OS redraws.
    /// The acquired slot stays reserved until presentation; repeated event-loop
    /// passes cannot consume a second native notification for the same frame.
    fn frame_ready(&mut self) -> GuiResult<bool> {
        if let Some(Backend::Gpu(gpu)) = &mut self.backend {
            let readiness = gpu.frame_ready();

            if let Some(ready) = gpu_recovery::recover_readiness(self, readiness, |this, error| {
                diagnostics::report(format_args!(
                    "[rendering] {:?}: frame pacing failed; falling back: {error}",
                    this.window.id()
                ));
                this.use_software()
            })? {
                return Ok(ready);
            }
        }

        if let Some(Backend::Software(software)) = &mut self.backend {
            return Ok(software.frame_ready());
        }

        Ok(true)
    }

    fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        validate_size(width, height)?;

        if self.size == (width, height) {
            return Ok(());
        }

        self.size = (width, height);

        match self.backend.as_mut().unwrap() {
            Backend::Gpu(gpu) => {
                let resized = gpu.resize(width, height);
                gpu_recovery::recover_resize(self, resized, |this, error| {
                    diagnostics::report(format_args!(
                        "[rendering] {:?}: GPU resize failed; falling back: {error}",
                        this.window.id()
                    ));
                    this.use_software()
                })?;
            }
            Backend::Software(software) => software.resize(width, height)?,
        }

        Ok(())
    }

    fn render<T>(&mut self, draw: impl FnOnce(&Canvas) -> GuiResult<T>) -> GuiResult<T> {
        match self.backend.as_mut().unwrap() {
            Backend::Gpu(gpu) => {
                // Finish the GPU borrow before recovery can replace the backend.
                // The phase value retains the drawn result and native error;
                // passing the backend presenter as receiver avoids a window Rc clone.
                let frame =
                    gpu_recovery::draw_and_present(gpu, |gpu| gpu.draw(draw), |gpu| gpu.present())?;
                gpu_recovery::finish_frame(
                    self,
                    frame,
                    |this, error| {
                        diagnostics::report(format_args!(
                            "[rendering] {:?}: GPU presentation failed; falling back: {error}",
                            this.window.id()
                        ));
                        this.use_software()
                    },
                    |this| this.window.request_redraw(),
                )
            }
            Backend::Software(software) => software.render(draw),
        }
    }
}
