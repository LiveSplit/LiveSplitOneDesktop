//! Windows presentation selection, shared resources and per-window GPU recovery.
//!
//! Widgets only ever see the graphics canvas; native leaf presenters own their actual
//! buffers. Keeping fallback here means a lost GPU never requires rebuilding UI
//! state. Callers create windows with this context's attributes, keep all access on
//! the UI thread and skip drawing minimized surfaces. Field order preserves native
//! resources before their retained window; this does not resolve parent teardown.

use crate::platform::{backend::NativeWindow, windowing::NativeWindowOps};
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
use winit::{event_loop::OwnedDisplayHandle, window::WindowAttributes};

#[cfg(test)]
mod tests;

pub(crate) struct RenderContext {
    // One compositor clock paces every window: it is the software presenters'
    // only admission and gates GPU presenters before DXGI's (see
    // `Presenter::frame_ready`). It starts with the first window that renders.
    compositor_clock: Rc<OnceCell<Option<Rc<compositor_clock::CompositorClock>>>>,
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
            compositor_clock: Rc::new(OnceCell::new()),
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
        window: NativeWindow,
        options: SurfaceOptions,
    ) -> GuiResult<Presenter> {
        // Windows selects alpha handling from its native transparent-window contract.
        let _ = options.preserve_alpha;
        let transparent = options.transparent;
        let mut presenter = Presenter {
            backend: None,
            window,
            compositor_clock: self.compositor_clock.clone(),
            gpu_tick: None,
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

/// Whether a GPU frame may go on to DXGI admission: once its compositor tick
/// has arrived, or at once without a clock. `tick` names the awaited tick and
/// stays set until the frame renders, so repeated checks share one wait.
fn gpu_tick_ready(
    clock: Option<&compositor_clock::CompositorClock>,
    tick: &mut Option<u64>,
) -> bool {
    clock.is_none_or(|clock| clock.frame_ready(tick))
}

/// The sync interval GPU frames present with: 0 while the compositor clock
/// paces them to one per refresh, 1 when nothing else would.
fn gpu_sync_interval(clock: Option<&compositor_clock::CompositorClock>) -> u32 {
    if clock.is_some_and(compositor_clock::CompositorClock::available) {
        0
    } else {
        1
    }
}

enum Backend {
    Gpu(gpu::Presenter),
    Software(software::Presenter),
}

pub(crate) struct Presenter {
    // Drop presentation resources before the final NativeWindow: DXGI/DComp/GDI
    // resources must never outlive the HWND to which they are attached.
    backend: Option<Backend>,
    window: NativeWindow,
    compositor_clock: Rc<OnceCell<Option<Rc<compositor_clock::CompositorClock>>>>,
    /// The compositor tick the next GPU frame waits for, once one was asked
    /// for; cleared when that frame renders.
    gpu_tick: Option<u64>,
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

    /// The shared compositor clock, started by the first window that asks.
    /// `None` before Windows 11, where the export is missing, or when it fails
    /// to start: software windows then pace with a timer and GPU windows with
    /// DXGI alone.
    fn compositor_clock(&self) -> Option<Rc<compositor_clock::CompositorClock>> {
        self.compositor_clock
            .get_or_init(|| {
                match compositor_clock::CompositorClock::new(self.wake.clone()) {
                    Ok(Some(clock)) => {
                        diagnostics::report(format_args!(
                            "[rendering] frame pacing uses the Windows compositor clock"
                        ));
                        Some(Rc::new(clock))
                    }
                    Ok(None) => {
                        diagnostics::report(format_args!(
                            "[rendering] compositor clock API unavailable; pacing without it"
                        ));
                        None
                    }
                    Err(error) => {
                        diagnostics::report(format_args!(
                            "[rendering] compositor clock initialization failed; pacing without it: {error}"
                        ));
                        None
                    }
                }
            })
            .clone()
    }

    fn use_software(&mut self) -> GuiResult<()> {
        let clock = self.compositor_clock();
        backend_replacement::replace(
            &mut self.backend,
            || software::Presenter::new(self.window.clone(), self.transparent, clock),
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
        if matches!(self.backend, Some(Backend::Gpu(_)))
            && !gpu_tick_ready(self.compositor_clock().as_deref(), &mut self.gpu_tick)
        {
            // GPU frames present with a sync interval of 0 while this clock
            // runs (see `render`), so DXGI's frame-latency handle signals as
            // soon as the GPU has processed the previous frame and no longer
            // limits a window to one frame per refresh. The compositor tick
            // does: each window is admitted once per composition, sampling
            // its animation just after the previous one, as software windows
            // are. DXGI still keeps the swap chain from running ahead of the
            // GPU. The clock wakes the loop on its tick, so nothing polls.
            return Ok(false);
        }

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
        // While the compositor clock admits one frame per refresh, hand
        // each frame to DWM without waiting for a refresh of its own.
        // With a sync interval of 1, a frame queues behind the previous
        // one until DWM retires it, and DWM sometimes retires one
        // window's frames several refreshes late while another window
        // keeps presenting (seen with a running timer beside the layout
        // editor): the waiting window then froze for up to 80 ms.
        // Without the clock nothing else paces the GPU, so keep 1.
        let sync_interval = gpu_sync_interval(self.compositor_clock().as_deref());

        match self.backend.as_mut().unwrap() {
            Backend::Gpu(gpu) => {
                // This frame used its compositor tick; the next one waits for
                // a later tick.
                self.gpu_tick = None;
                // Finish the GPU borrow before recovery can replace the backend.
                // The phase value retains the drawn result and native error;
                // passing the backend presenter as receiver avoids a window Rc clone.
                let frame = gpu_recovery::draw_and_present(
                    gpu,
                    |gpu| gpu.draw(draw),
                    |gpu| gpu.present(sync_interval),
                )?;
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
