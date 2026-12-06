//! Direct2D renders straight into DXGI buffers owned by DirectComposition.
//!
//! One Direct3D 11 device, Direct2D device context and composition device are
//! shared by all windows on the event-loop thread. Sharing the context shares
//! its brushes and the bitmaps images upload for it, and avoids creating a
//! device for each short-lived popup. There is no GPU readback in the
//! presentation path.
//!
//! Direct3D 11 synchronizes the swap chain's buffers itself, so unlike the
//! Direct3D 12 presenter there is no fence: resizing only has to release the
//! Direct2D bitmap that targets the back buffer.

use crate::{
    GuiResult, diagnostics,
    graphics::{Canvas, buffers::size::validate_size, factories},
    host::wake::WakeHandle,
    platform::{
        backend::NativeWindow,
        os::windows::{
            self,
            present::{
                self, BUFFER_COUNT, frame_admission, styles, workers::frame_wait::FrameWaiter,
            },
        },
        windowing::NativeWindowOps,
    },
    presentation::contracts::SurfaceOptions,
};
use ::windows::{
    Win32::{
        Foundation::{HMODULE, HWND, S_OK},
        Graphics::{
            Direct2D::{
                Common::{
                    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
                },
                D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
                D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, ID2D1Bitmap1,
                ID2D1Device,
            },
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0,
                D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
            },
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11Device,
            },
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
                IDCompositionVisual,
            },
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED,
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory2, IDXGISurface, IDXGISwapChain2,
            },
        },
    },
    core::{HRESULT, Interface},
};
use std::{cell::RefCell, io, rc::Rc};

/// Direct2D runs on any of these; it only needs BGRA render targets.
const FEATURE_LEVELS: [D3D_FEATURE_LEVEL; 4] = [
    D3D_FEATURE_LEVEL_11_1,
    D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_10_0,
];

pub(crate) struct Device {
    // The canvas's context and cached brushes belong to the Direct2D device,
    // which uses the Direct3D device; drop them in that order.
    canvas: Canvas,
    _d2d: ID2D1Device,
    d3d: ID3D11Device,
    factory: IDXGIFactory2,
    composition: IDCompositionDevice,
    /// Set by tests to simulate a lost device without disturbing the driver.
    #[cfg(test)]
    abandoned: bool,
}

impl Device {
    pub(crate) fn new() -> GuiResult<Self> {
        let mut d3d = None;
        // SAFETY: The out parameter is valid; a null adapter selects the
        // default hardware adapter. BGRA support is what Direct2D requires.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&FEATURE_LEVELS),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
        }
        let d3d: ID3D11Device = d3d.ok_or_else(|| io::Error::other("no Direct3D 11 device"))?;
        let dxgi: IDXGIDevice = d3d.cast()?;

        // SAFETY: The DXGI device is live; these are plain queries.
        let adapter = unsafe { dxgi.GetAdapter()? };
        // SAFETY: As above.
        let description = unsafe { adapter.GetDesc()? };
        let name = String::from_utf16_lossy(&description.Description);
        diagnostics::report(format_args!(
            "[rendering] Direct3D 11 adapter: {}",
            name.trim_end_matches('\0')
        ));
        // SAFETY: Every adapter's parent is the factory that created it.
        let factory: IDXGIFactory2 = unsafe { adapter.GetParent()? };

        // SAFETY: The DXGI device is live and supports BGRA targets.
        let d2d = unsafe { factories().d2d.CreateDevice(&dxgi)? };
        // SAFETY: The Direct2D device is live.
        let context = unsafe { d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
        // SAFETY: The context is live; this only sets drawing state. One
        // unit per pixel; each window sets its text antialiasing per frame.
        unsafe { context.SetDpi(96.0, 96.0) };
        // SAFETY: The DXGI device is live.
        let composition = unsafe { DCompositionCreateDevice(&dxgi)? };

        Ok(Self {
            canvas: Canvas::new(context, None, false),
            _d2d: d2d,
            d3d,
            factory,
            composition,
            #[cfg(test)]
            abandoned: false,
        })
    }

    fn swap_chain(&self, size: (u32, u32), transparent: bool) -> GuiResult<IDXGISwapChain2> {
        // SAFETY: The device and description are live for the call.
        let chain = unsafe {
            self.factory.CreateSwapChainForComposition(
                &self.d3d,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: BUFFER_COUNT,
                    Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: if transparent {
                        DXGI_ALPHA_MODE_PREMULTIPLIED
                    } else {
                        DXGI_ALPHA_MODE_IGNORE
                    },
                    ..Default::default()
                },
                None,
            )?
        };
        Ok(chain.cast()?)
    }

    fn back_buffer_target(
        &self,
        chain: &IDXGISwapChain2,
        subpixel_text: bool,
    ) -> GuiResult<ID2D1Bitmap1> {
        // SAFETY: The swap chain is live and buffer 0 exists.
        let surface: IDXGISurface = unsafe { chain.GetBuffer(0)? };
        // Direct2D only renders ClearType text into a target whose alpha it
        // may ignore. Other windows draw premultiplied pixels even when opaque
        // (DWM then ignores alpha), so their buffers hold what Skia's would,
        // including transparent clears.
        let alpha_mode = if subpixel_text {
            D2D1_ALPHA_MODE_IGNORE
        } else {
            D2D1_ALPHA_MODE_PREMULTIPLIED
        };
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: alpha_mode,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        // SAFETY: The surface belongs to the context's device and outlives
        // the bitmap, which the presenter releases before resizing.
        let bitmap = unsafe {
            self.canvas
                .context()
                .CreateBitmapFromDxgiSurface(&surface, Some(&properties))?
        };
        Ok(bitmap)
    }

    fn check(&self) -> GuiResult<()> {
        #[cfg(test)]
        if self.abandoned {
            return Err(io::Error::other("the test abandoned the GPU device").into());
        }

        // SAFETY: The device is live; this only queries its removal status.
        unsafe { self.d3d.GetDeviceRemovedReason()? };
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn abandon_for_test(&mut self) {
        // Exercise real failure handling and backend recovery without
        // disrupting the user's display driver or removing a physical device.
        self.abandoned = true;
    }
}

/// D3D11 renames buffer zero after a successful sequential flip. Its DXGI
/// buffer *index* can therefore stay zero while the underlying pixels rotate.
/// After one complete rotation every writable buffer is `BUFFER_COUNT` frames old.
#[derive(Default)]
struct FlipSequence {
    consecutive: u8,
}

impl FlipSequence {
    fn age(&self) -> u8 {
        if u32::from(self.consecutive) == BUFFER_COUNT {
            self.consecutive
        } else {
            0
        }
    }

    fn presented(&mut self, status: HRESULT) {
        self.consecutive = if status == S_OK {
            (self.consecutive + 1).min(BUFFER_COUNT as u8)
        } else {
            // A successful status such as occlusion need not sequence a frame.
            0
        };
    }
}

pub(crate) struct Presenter {
    frame_waiter: FrameWaiter,
    frame_acquired: bool,
    history: FlipSequence,
    // Release the back-buffer bitmap before its swap chain, shared device and
    // HWND.
    target_bitmap: Option<ID2D1Bitmap1>,
    target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain2,
    device: Rc<RefCell<Device>>,
    window: NativeWindow,
    subpixel_text: bool,
    size: (u32, u32),
}

impl Presenter {
    pub(crate) fn new(
        device: Rc<RefCell<Device>>,
        window: NativeWindow,
        options: SurfaceOptions,
        wake: WakeHandle,
    ) -> GuiResult<Self> {
        let transparent = options.transparent;
        let subpixel_text = present::uses_subpixel_text(options);
        let shared = device.borrow();
        shared.check()?;

        let hwnd = HWND(
            windows::present::window_hwnd(&window)
                .ok_or_else(|| io::Error::other("window has no HWND"))?,
        );

        let size = window.surface_size();
        // DXGI cannot create zero-sized composition buffers. A minimized window
        // uses a placeholder until its first nonzero resize; it is never drawn.
        let size = (size.width.max(1), size.height.max(1));
        validate_size(size.0, size.1)?;
        let swap_chain = shared.swap_chain(size, transparent)?;
        // SAFETY: The swap chain is live.
        unsafe { swap_chain.SetMaximumFrameLatency(1)? };

        let frame_waiter = FrameWaiter::new(
            // SAFETY: This UI-thread-owned swap chain stays live for the call.
            // FrameWaiter takes ownership of the returned waitable handle.
            unsafe { swap_chain.GetFrameLatencyWaitableObject() },
            wake,
        )?;
        // SAFETY: The composition device, HWND and swap chain are live; the
        // target and visual are released before the window.
        let (target, visual) = unsafe {
            let target = shared.composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = shared.composition.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
            shared.composition.Commit()?;
            (target, visual)
        };

        drop(shared);

        let mut presenter = Self {
            frame_waiter,
            frame_acquired: false,
            history: FlipSequence::default(),
            target_bitmap: None,
            target,
            _visual: visual,
            swap_chain,
            device,
            window,
            subpixel_text,
            size,
        };

        presenter.wrap_back_buffer()?;
        styles::set_gpu_composition_style(&presenter.window)?;
        Ok(presenter)
    }

    /// Wrap the back buffer as a Direct2D target. With Direct3D 11 flip
    /// chains, buffer 0 always names the current back buffer, so one bitmap
    /// serves every frame until the next resize.
    fn wrap_back_buffer(&mut self) -> GuiResult<()> {
        self.target_bitmap = Some(
            self.device
                .borrow()
                .back_buffer_target(&self.swap_chain, self.subpixel_text)?,
        );
        Ok(())
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        if width == 0 || height == 0 || self.size == (width, height) {
            return Ok(());
        }

        self.device.borrow().check()?;
        // ResizeBuffers requires every reference to the old buffers to be
        // gone, including the context's current target.
        self.target_bitmap = None;
        // SAFETY: The context is live; clearing its target releases the
        // back buffer. No drawing session is open between frames.
        unsafe { self.device.borrow().canvas.context().SetTarget(None) };
        // SAFETY: No references to the buffers remain.
        unsafe {
            self.swap_chain.ResizeBuffers(
                BUFFER_COUNT,
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
            )?;
        }

        self.size = (width, height);
        self.history = FlipSequence::default();
        self.wrap_back_buffer()
    }

    pub(crate) fn frame_ready(&mut self) -> GuiResult<bool> {
        let Self {
            frame_acquired,
            device,
            frame_waiter,
            ..
        } = self;
        frame_admission::acquire(
            frame_acquired,
            || device.borrow().check(),
            || frame_waiter.try_acquire(),
        )
    }

    pub(crate) fn draw<T>(
        &mut self,
        draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>,
    ) -> GuiResult<T> {
        debug_assert!(
            self.frame_acquired,
            "every GPU frame must wait for DXGI admission"
        );

        // A lost device is not checked here: drawing on it is harmless, and
        // reporting the loss from `present` lets recovery keep this frame's
        // result instead of treating the loss as an application error.
        let device = self.device.borrow();
        let canvas = &device.canvas;
        let bitmap = self
            .target_bitmap
            .as_ref()
            .ok_or_else(|| io::Error::other("missing Direct2D back-buffer target"))?;
        // A window that failed before presenting may have left the shared
        // context mid-frame; close that session before retargeting it.
        if let Err(error) = canvas.end_draw() {
            diagnostics::report(format_args!(
                "[rendering] Cannot end a previous Direct2D frame: {error}"
            ));
        }

        // SAFETY: The bitmap is a target of this context's device, and no
        // drawing session is open.
        unsafe { canvas.context().SetTarget(bitmap) };
        canvas.reset();
        // The context is shared, so each window sets its own text mode.
        canvas.set_subpixel_text(self.subpixel_text);
        let result = draw(canvas, self.history.age());
        if result.is_err() {
            self.history = FlipSequence::default();
            // The frame will not be presented, but the shared context must
            // be ready for the next window. Errors here are Direct2D's (a
            // lost device) and resurface when this window next presents; the
            // application's error is the one to return.
            if let Err(error) = canvas.end_draw() {
                diagnostics::report(format_args!(
                    "[rendering] Cannot end an abandoned Direct2D frame: {error}"
                ));
            }
        }

        // A successful frame's session stays open until `present`, so a lost
        // device reported by EndDraw counts as a presentation failure (which
        // selects the software backend), not as an application drawing error.
        result
    }

    /// Queue the drawn frame for composition. `sync_interval` 1 waits for
    /// the next refresh; 0 hands the frame to DWM at once, which then shows
    /// the newest frame at its next composition. Callers pass 0 only while
    /// the compositor clock already limits them to one frame per refresh.
    pub(crate) fn present(&mut self, sync_interval: u32) -> GuiResult<()> {
        let Self {
            frame_acquired,
            window,
            swap_chain,
            device,
            ..
        } = self;
        frame_admission::present(frame_acquired, || {
            let device = device.borrow();
            // End the session before anything can fail, so the shared context
            // never stays mid-frame for the next window.
            let ended = device.canvas.end_draw();
            device.check()?;
            ended?;
            styles::set_gpu_composition_style(window)?;
            window.pre_present_notify();
            // DWM composes this flip-model chain; CPU and GPU work remain
            // asynchronous, with no per-frame CPU wait or readback.
            // SAFETY: The owned swap chain is live and the frame's drawing
            // session has ended.
            let status = unsafe { swap_chain.Present(sync_interval, DXGI_PRESENT(0)) };
            self.history.presented(status);
            status.ok()?;
            Ok(())
        })
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        // Stop the frame waiter first, so it no longer waits on this swap
        // chain's latency handle or wakes the loop while the window's
        // presentation is torn down.
        self.frame_waiter.stop();
        let device = self.device.borrow();
        // SAFETY: The target and composition device remain owned on this UI
        // thread. Detach before releasing the swap chain; even a failed
        // detach must still release the buffers below.
        unsafe {
            if let Err(error) = self.target.SetRoot(None::<&IDCompositionVisual>) {
                diagnostics::report(format_args!(
                    "[rendering] Cannot detach composition target: {error}"
                ));
            }

            if let Err(error) = device.composition.Commit() {
                diagnostics::report(format_args!(
                    "[rendering] Cannot commit composition teardown: {error}"
                ));
            }
        }

        // The shared context may still target this window's back buffer, and
        // a frame this window drew but never presented may still be open.
        if let Err(error) = device.canvas.end_draw() {
            diagnostics::report(format_args!(
                "[rendering] Cannot end an unpresented Direct2D frame: {error}"
            ));
        }

        // SAFETY: The session has ended, so the target can be released.
        unsafe { device.canvas.context().SetTarget(None) };
        self.target_bitmap = None;
    }
}

/// Run a windowless pixel test on an isolated hardware canvas. Tests using
/// this fixture require a hardware adapter and must be explicitly enabled.
#[cfg(any(test, feature = "test-support"))]
#[track_caller]
pub fn with_test_gpu_canvas(size: (i32, i32), draw: impl FnOnce(&Canvas)) {
    use ::windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
    let device = Device::new().unwrap();
    let canvas = &device.canvas;
    let properties = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        ..Default::default()
    };
    // SAFETY: The bitmap and canvas share a device. The context retains the target
    // until the callback finishes and its drawing session is closed below.
    unsafe {
        let target = canvas
            .context()
            .CreateBitmap(
                D2D_SIZE_U {
                    width: size.0 as u32,
                    height: size.1 as u32,
                },
                None,
                0,
                &properties,
            )
            .unwrap();
        canvas.context().SetTarget(&target);
    }
    draw(canvas);
    canvas.end_draw().unwrap();
    // SAFETY: The drawing session has ended.
    unsafe { canvas.context().SetTarget(None) };
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::{
            AlphaType, Canvas, Color, ColorType, ImageInfo, RRect, Rect, factories,
            text::{
                FontContext, FontMgr, ParagraphBuilder, ParagraphStyle, TextAntialiasing, TextStyle,
            },
        },
        platform::os::windows::present::{
            d2d::{
                D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_PROPERTIES1, D2D1_PIXEL_FORMAT,
                DXGI_FORMAT_B8G8R8A8_UNORM, Device,
            },
            software,
        },
        presentation::contracts::SurfaceOptions,
    };
    use ::windows::{
        Win32::Graphics::{
            Direct2D::{
                Common::D2D_SIZE_U, D2D1_BITMAP_OPTIONS_TARGET, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
            },
            DirectWrite::{
                DWRITE_GRID_FIT_MODE_ENABLED, DWRITE_PIXEL_GEOMETRY_RGB,
                DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
            },
        },
        core::Interface,
    };

    /// Target size in pixels: room for one line of 14-pixel text.
    const SIZE: (u32, u32) = (160, 24);

    /// How many pixels must show distinct color channels to count as
    /// subpixel text; grayscale text has none.
    const MIN_TINTED_PIXELS: usize = 10;

    #[track_caller]
    fn paint_sample(canvas: &Canvas, clipped: bool) {
        let fonts = FontContext::new(FontMgr::new());
        let mut text_style = TextStyle::new();
        text_style
            .set_font_families(&["Fira Sans"])
            .set_font_size(14.0)
            .set_color(Color::BLACK);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text("Subpixel text");
        let mut paragraph = builder.build();
        paragraph.layout(SIZE.0 as f32);

        canvas.clear(Color::WHITE);
        let save_count = canvas.save();
        if clipped {
            // Rounded clips are Direct2D layers, which drop ClearType unless
            // they start from their background.
            canvas.clip_rrect(
                RRect::new_rect_xy(Rect::from_wh(SIZE.0 as f32, SIZE.1 as f32), 6.0, 6.0),
                true,
            );
        }
        paragraph.paint(canvas, (2.0, 2.0));
        canvas.restore_to_count(save_count);
    }

    /// Pixels whose red and blue channels differ, as only ClearType's
    /// per-channel coverage produces for black text on white.
    #[track_caller]
    fn tinted_pixels(device: &Device, subpixel: bool, clipped: bool) -> usize {
        let canvas = &device.canvas;
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
            ..Default::default()
        };
        // SAFETY: The context is live and outside a drawing session; the
        // target belongs to its device and outlives the drawing below.
        let target = unsafe {
            canvas
                .context()
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: SIZE.0,
                        height: SIZE.1,
                    },
                    None,
                    0,
                    &properties,
                )
                .unwrap()
        };
        // SAFETY: As above.
        unsafe { canvas.context().SetTarget(&target) };
        canvas.reset();
        canvas.set_subpixel_text(subpixel);

        paint_sample(canvas, clipped);
        let info = ImageInfo::new(
            (SIZE.0 as i32, SIZE.1 as i32),
            ColorType::RGBA8888,
            AlphaType::Premul,
        );
        let mut pixels = vec![0; info.compute_min_byte_size()];
        assert!(canvas.read_pixels(&info, &mut pixels, info.min_row_bytes(), (0, 0)));
        // SAFETY: The read ended the session; release the target.
        unsafe { canvas.context().SetTarget(None) };

        count_tinted(&pixels)
    }

    /// Black on white must produce ink in both modes. Only ClearType
    /// produces edges with different red and blue coverage.
    #[track_caller]
    fn count_tinted(pixels: &[u8]) -> usize {
        assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[1] < 128));
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|[r, _, b, _]| r.abs_diff(*b) > 8)
            .count()
    }

    #[test]
    fn software_window_text_honors_opacity_and_antialiasing() {
        let fonts = factories();
        // A test machine can have flat pixel geometry or zero ClearType
        // intensity. Use a known RGB LCD for pixel checks after verifying
        // that the presenter selected the user's rendering parameters.
        // SAFETY: These are valid DirectWrite tuning values.
        let rgb = unsafe {
            fonts
                .dwrite
                .CreateCustomRenderingParams(
                    2.2,
                    1.0,
                    1.0,
                    1.0,
                    DWRITE_PIXEL_GEOMETRY_RGB,
                    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC,
                    DWRITE_GRID_FIT_MODE_ENABLED,
                )
                .unwrap()
        };

        for (transparent, preference, subpixel) in [
            (false, TextAntialiasing::Subpixel, true),
            (false, TextAntialiasing::Grayscale, false),
            (true, TextAntialiasing::Subpixel, false),
            (true, TextAntialiasing::Grayscale, false),
        ] {
            let options = SurfaceOptions {
                transparent,
                preserve_alpha: transparent,
                text_antialiasing: preference,
            };
            for clipped in [false, true] {
                let mut pixels = vec![0; (SIZE.0 * SIZE.1) as usize];
                software::draw_window_pixels(options, &mut pixels, SIZE, |canvas| {
                    // SAFETY: Only drawing state on this test's WIC target is accessed.
                    unsafe {
                        let context = canvas.context();
                        if subpixel {
                            assert_eq!(
                                context.GetTextAntialiasMode(),
                                D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
                            );
                            assert_eq!(
                                context.GetTextRenderingParams()?,
                                fonts.cleartype_rendering.cast()?
                            );
                            context.SetTextRenderingParams(&rgb);
                        } else {
                            assert_eq!(
                                context.GetTextAntialiasMode(),
                                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
                            );
                        }
                    }

                    paint_sample(canvas, clipped);
                    Ok(())
                })
                .unwrap();

                let tinted = count_tinted(bytemuck::cast_slice(&pixels));
                if subpixel {
                    assert!(
                        tinted >= MIN_TINTED_PIXELS,
                        "clipped={clipped}, tinted={tinted}"
                    );
                } else {
                    assert_eq!(tinted, 0);
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a Direct3D 11 hardware adapter, no window"]
    fn composition_buffer_age_matches_the_pixels_direct2d_receives() {
        use crate::platform::os::windows::present::d2d::FlipSequence;
        use ::windows::Win32::Graphics::Dxgi::DXGI_PRESENT;

        let device = Device::new().unwrap();
        let chain = device.swap_chain(SIZE, true).unwrap();
        let target = device.back_buffer_target(&chain, false).unwrap();
        let canvas = &device.canvas;
        // SAFETY: The bitmap is owned by this device and outlives the draws.
        unsafe { canvas.context().SetTarget(&target) };
        let mut history = FlipSequence::default();
        let info = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul);
        let mut checked = 0;
        for frame in 0..6_u8 {
            let age = history.age();
            if age > 0 {
                let mut pixel = [0; 4];
                assert!(canvas.read_pixels(&info, &mut pixel, 4, (0, 0)));
                assert_eq!(pixel, [frame - age, 0, 0, 255], "frame {frame}, age {age}");
                checked += 1;
            }
            canvas.clear(Color::from_argb(255, frame, 0, 0));
            canvas.end_draw().unwrap();
            // SAFETY: The offscreen composition chain owns this completed buffer.
            let status = unsafe { chain.Present(0, DXGI_PRESENT(0)) };
            status.ok().unwrap();
            history.presented(status);
        }
        assert!(
            checked > 0,
            "a previously drawn buffer must have been tested"
        );
    }

    #[test]
    #[ignore = "requires a Direct3D 11 hardware adapter, no window"]
    fn cached_device_rows_replace_old_ink() {
        use crate::graphics::canvas::tests::{LAYER_SIZE, verify_cached_region};
        super::with_test_gpu_canvas(LAYER_SIZE, verify_cached_region);
    }

    #[test]
    #[ignore = "requires a Direct3D 11 hardware adapter"]
    fn subpixel_text_tints_glyph_edges_only_when_enabled() {
        let device = Device::new().unwrap();
        for clipped in [false, true] {
            assert!(tinted_pixels(&device, true, clipped) >= MIN_TINTED_PIXELS);
            assert_eq!(tinted_pixels(&device, false, clipped), 0);
        }
    }
}
