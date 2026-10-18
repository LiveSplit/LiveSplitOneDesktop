//! Presentation owns native resources; widgets only ever see a Skia canvas.
//!
//! Windows normally renders into D3D12 swap-chain buffers. Other platforms and
//! machines without a usable GPU draw directly into software presentation memory.
//! Keeping the fallback here also means a lost GPU never requires rebuilding UI state.

use crate::GuiResult;
use skia_safe::Canvas;
#[cfg(not(target_os = "windows"))]
use softbuffer::Context;
#[cfg(target_os = "windows")]
use std::cell::OnceCell;
use std::{cell::RefCell, io, rc::Rc};
use winit::{
    event_loop::OwnedDisplayHandle,
    window::{Window, WindowAttributes},
};

mod backend_replacement;
#[cfg(target_os = "windows")]
mod bitmap;
#[cfg(target_os = "windows")]
mod compositor_clock;
#[cfg(target_os = "windows")]
mod d3d;
#[cfg(target_os = "windows")]
mod frame_wait;
#[cfg(target_os = "windows")]
mod gpu_recovery;
// Portable production consumes conversion policy; Windows includes it only for
// the host-runnable regressions, without changing either native presenter path.
#[cfg(any(not(target_os = "windows"), test))]
mod pixels;
mod raster;
#[cfg(not(target_os = "windows"))]
mod software;
#[cfg(target_os = "windows")]
#[path = "software_windows.rs"]
mod software;
#[cfg(test)]
mod tests;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(all(test, target_os = "windows"))]
mod worker_tests;
#[cfg(target_os = "windows")]
pub(crate) use windows::window_hwnd;

pub(crate) struct RenderContext {
    #[cfg(not(target_os = "windows"))]
    display: OwnedDisplayHandle,
    // Lazy initialization lets a working GPU renderer run without requiring a
    // software display connection or allocating GDI resources for every window.
    #[cfg(not(target_os = "windows"))]
    software: Rc<RefCell<Option<Context<OwnedDisplayHandle>>>>,
    #[cfg(target_os = "windows")]
    software_clock: Rc<OnceCell<Option<Rc<compositor_clock::CompositorClock>>>>,
    #[cfg(target_os = "windows")]
    gpu: Option<Rc<RefCell<d3d::Device>>>,
}

impl RenderContext {
    pub(crate) fn new(display: OwnedDisplayHandle, hardware_acceleration: bool) -> Self {
        #[cfg(not(target_os = "windows"))]
        let _ = hardware_acceleration;
        #[cfg(target_os = "windows")]
        let gpu = if !hardware_acceleration {
            // Decide before creating the device or any windows. Switching an
            // existing HWND would need native-style recovery, and releasing a
            // live device does not necessarily reclaim driver startup caches.
            eprintln!("[rendering] hardware acceleration disabled in settings; using software");
            None
        } else {
            match d3d::Device::new() {
                Ok(device) => Some(Rc::new(RefCell::new(device))),
                Err(error) => {
                    eprintln!("[rendering] D3D12 initialization failed; using software: {error}");
                    None
                }
            }
        };
        #[cfg(target_os = "windows")]
        let _ = display;
        Self {
            #[cfg(not(target_os = "windows"))]
            display,
            #[cfg(not(target_os = "windows"))]
            software: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            software_clock: Rc::new(OnceCell::new()),
            #[cfg(target_os = "windows")]
            gpu,
        }
    }

    pub(crate) fn window_attributes(&self, attributes: WindowAttributes) -> WindowAttributes {
        #[cfg(target_os = "windows")]
        {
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
        #[cfg(not(target_os = "windows"))]
        attributes
    }

    pub(crate) fn create_presenter(
        &self,
        window: Rc<dyn Window>,
        transparent: bool,
        preserve_alpha: bool,
    ) -> GuiResult<Presenter> {
        #[cfg(target_os = "windows")]
        let _ = preserve_alpha;
        let mut presenter = Presenter {
            backend: None,
            window,
            #[cfg(not(target_os = "windows"))]
            display: self.display.clone(),
            #[cfg(not(target_os = "windows"))]
            software: self.software.clone(),
            #[cfg(target_os = "windows")]
            software_clock: self.software_clock.clone(),
            transparent,
            #[cfg(not(target_os = "windows"))]
            preserve_alpha,
            size: (0, 0),
        };
        #[cfg(target_os = "windows")]
        if let Some(device) = &self.gpu {
            match d3d::Presenter::new(device.clone(), presenter.window.clone(), transparent) {
                Ok(gpu) => {
                    eprintln!(
                        "[rendering] {:?}: D3D12 / DirectComposition (alpha={transparent})",
                        presenter.window.id()
                    );
                    presenter.backend = Some(Backend::Gpu(gpu));
                }
                Err(error) => eprintln!(
                    "[rendering] {:?}: GPU window initialization failed: {error}",
                    presenter.window.id()
                ),
            }
        }
        if presenter.backend.is_none() {
            presenter.use_software()?;
        }
        Ok(presenter)
    }
}

enum Backend {
    #[cfg(target_os = "windows")]
    Gpu(d3d::Presenter),
    Software(software::Presenter),
}

pub(crate) struct Presenter {
    // Drop presentation resources before the final Rc<dyn Window>: DXGI/DComp/GDI
    // resources must never outlive the HWND to which they are attached.
    backend: Option<Backend>,
    window: Rc<dyn Window>,
    #[cfg(not(target_os = "windows"))]
    display: OwnedDisplayHandle,
    #[cfg(not(target_os = "windows"))]
    software: Rc<RefCell<Option<Context<OwnedDisplayHandle>>>>,
    #[cfg(target_os = "windows")]
    software_clock: Rc<OnceCell<Option<Rc<compositor_clock::CompositorClock>>>>,
    transparent: bool,
    // Native softbuffer alpha is independent of Windows layered-window styling.
    // Retain it across backend fallback for timer backgrounds and popup corners.
    #[cfg(not(target_os = "windows"))]
    preserve_alpha: bool,
    size: (u32, u32),
}

impl Presenter {
    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn is_gpu(&self) -> bool {
        match self.backend {
            #[cfg(target_os = "windows")]
            Some(Backend::Gpu(_)) => true,
            _ => false,
        }
    }

    /// Native clocks may pace either rendering backend. A temporary software
    /// clock failure re-enables animation deadlines until the next successful
    /// probe; renderer selection itself does not change.
    pub(crate) fn is_frame_paced(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            match &self.backend {
                Some(Backend::Gpu(_)) => true,
                Some(Backend::Software(software)) => software.is_frame_paced(),
                None => false,
            }
        }
        #[cfg(not(target_os = "windows"))]
        false
    }

    /// Nonblocking admission for every natively paced frame, including input/OS redraws.
    /// The acquired slot stays reserved until presentation; repeated event-loop
    /// passes cannot consume a second native notification for the same frame.
    pub(crate) fn frame_ready(&mut self) -> GuiResult<bool> {
        #[cfg(target_os = "windows")]
        if let Some(Backend::Gpu(gpu)) = &mut self.backend {
            let readiness = gpu.frame_ready();
            if let Some(ready) = gpu_recovery::recover_readiness(self, readiness, |this, error| {
                eprintln!(
                    "[rendering] {:?}: frame pacing failed; falling back: {error}",
                    this.window.id()
                );
                this.use_software()
            })? {
                return Ok(ready);
            }
        }
        #[cfg(target_os = "windows")]
        if let Some(Backend::Software(software)) = &mut self.backend {
            return Ok(software.frame_ready());
        }
        Ok(true)
    }

    fn use_software(&mut self) -> GuiResult<()> {
        backend_replacement::replace(
            &mut self.backend,
            || {
                #[cfg(not(target_os = "windows"))]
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
                #[cfg(target_os = "windows")]
                let software = {
                    // Initialize once, and only when a software window exists. Hardware
                    // rendering pays for neither a GDI context nor a software waiter.
                    let clock = self.software_clock.get_or_init(|| {
                        match compositor_clock::CompositorClock::new() {
                            Ok(Some(clock)) => {
                                eprintln!("[rendering] software pacing uses the Windows compositor clock");
                                Some(Rc::new(clock))
                            }
                            Ok(None) => {
                                eprintln!("[rendering] compositor clock API unavailable; using software timer");
                                None
                            }
                            Err(error) => {
                                eprintln!("[rendering] compositor clock initialization failed; using software timer: {error}");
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
        // itself; Windows now owns a separate native software implementation.
        #[cfg(target_os = "windows")]
        eprintln!(
            "[rendering] {:?}: native Windows software rendering (alpha={})",
            self.window.id(),
            self.transparent
        );
        Ok(())
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        validate_size(width, height)?;
        if self.size == (width, height) {
            return Ok(());
        }
        self.size = (width, height);
        match self.backend.as_mut().unwrap() {
            #[cfg(target_os = "windows")]
            Backend::Gpu(gpu) => {
                let resized = gpu.resize(width, height);
                gpu_recovery::recover_resize(self, resized, |this, error| {
                    eprintln!(
                        "[rendering] {:?}: GPU resize failed; falling back: {error}",
                        this.window.id()
                    );
                    this.use_software()
                })?;
            }
            Backend::Software(software) => software.resize(width, height)?,
        }
        Ok(())
    }

    pub(crate) fn render<T>(&mut self, draw: impl FnOnce(&Canvas) -> GuiResult<T>) -> GuiResult<T> {
        match self.backend.as_mut().unwrap() {
            #[cfg(target_os = "windows")]
            Backend::Gpu(gpu) => {
                // Finish the GPU borrow before recovery can replace the backend.
                // The phase value retains the drawn result and native error;
                // passing the facade as receiver avoids a window Rc clone.
                let frame =
                    gpu_recovery::draw_and_present(gpu, |gpu| gpu.draw(draw), |gpu| gpu.present())?;
                gpu_recovery::finish_frame(
                    self,
                    frame,
                    |this, error| {
                        eprintln!(
                            "[rendering] {:?}: GPU presentation failed; falling back: {error}",
                            this.window.id()
                        );
                        this.use_software()
                    },
                    |this| this.window.request_redraw(),
                )
            }
            Backend::Software(software) => software.render(draw),
        }
    }
}

fn validate_size(width: u32, height: u32) -> GuiResult<()> {
    if width > i32::MAX as u32
        || height > i32::MAX as u32
        || (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .is_none_or(|n| n > isize::MAX as usize)
    {
        return Err(io::Error::other(format!(
            "render target size is out of range: {width}x{height}"
        ))
        .into());
    }
    Ok(())
}
