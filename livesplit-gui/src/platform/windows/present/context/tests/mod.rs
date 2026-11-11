//! Native presentation integration checks; pure primitives have their own tests.
//!
//! Cases using real Windows resources retain their explicit desktop opt-in. The
//! GPU pacing policy runs everywhere against a compositor clock with injected
//! ticks.
use crate::{
    application::tests,
    graphics::text::TextAntialiasing,
    platform::{
        backend::NativeWindow,
        windows::present::{context::*, window_hwnd},
        winit::{definition::with_surface_requirements, event_loop::wake_handle},
    },
    presentation::SurfaceOptions,
};
use std::{
    cell::Cell,
    io, thread,
    time::{Duration, Instant},
};
use winit::window::WindowAttributes;

#[cfg(target_os = "windows")]
mod native_teardown;

/// Options for a test window. Grayscale text keeps the GPU buffers
/// premultiplied, which the pixel oracle checks.
fn surface_options(transparent: bool) -> SurfaceOptions {
    SurfaceOptions {
        transparent,
        preserve_alpha: false,
        text_antialiasing: TextAntialiasing::Grayscale,
    }
}

// This test uses real hidden HWNDs and the real hardware driver. It is opt-in
// because headless CI and machines without D3D12 cannot satisfy the contract.
// Run with: cargo test -p livesplit-gui windows_presentation_lifecycle -- --ignored --nocapture
#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires a Windows desktop and a D3D12 hardware adapter"]
fn windows_presentation_lifecycle() {
    use crate::graphics::{AlphaType, Color, ColorType, ImageInfo, Paint, Rect};

    use winit::{
        application::ApplicationHandler,
        dpi::PhysicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::windows::EventLoopBuilderExtWindows,
        window::{Window, WindowId, WindowLevel},
    };

    fn draw_and_verify(canvas: &Canvas) -> GuiResult<()> {
        canvas.clear(Color::TRANSPARENT);
        let mut paint = Paint::default();
        paint.set_color(Color::RED);
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 8.0, 8.0), &paint);
        paint.set_color(Color::from_argb(128, 0, 0, 255));
        canvas.draw_rect(Rect::from_xywh(8.0, 0.0, 8.0, 8.0), &paint);
        let info = ImageInfo::new((17, 1), ColorType::RGBA8888, AlphaType::Premul);
        let mut pixels = [0; 17 * 4];
        // Readback is a test oracle only. Production presentation never asks
        // the GPU for pixels, and software presentation never copies a surface.
        assert!(canvas.read_pixels(&info, &mut pixels, 17 * 4, (0, 0)));
        assert_eq!(&pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&pixels[32..36], &[0, 0, 128, 128]);
        assert_eq!(&pixels[64..68], &[0, 0, 0, 0]);
        Ok(())
    }

    fn assert_software_styles(window: &dyn Window, transparent: bool, layered: bool) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, WS_BORDER, WS_CAPTION, WS_EX_LAYERED,
            WS_POPUP,
        };

        let hwnd = window_hwnd(window).unwrap();
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;

        assert_eq!(
            ex_style & WS_EX_LAYERED != 0,
            layered,
            "window mutation discarded the software surface style before the next frame"
        );

        if transparent {
            assert_eq!(
                style & (WS_CAPTION | WS_BORDER),
                0,
                "window mutation restored a native caption before the next frame"
            );

            assert_ne!(style & WS_POPUP, 0);
        }
    }

    struct Smoke {
        context: RenderContext,
        complete: Rc<Cell<bool>>,
    }
    impl ApplicationHandler for Smoke {
        fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
            tests::assert_frame_pacing(&self.context, event_loop, true);
            let mut windows = Vec::new();

            for transparent in [false, true] {
                let attributes = WindowAttributes::default()
                    .with_title("Skia presentation test")
                    .with_visible(false)
                    .with_decorations(!transparent)
                    .with_surface_size(PhysicalSize::new(64, 48));
                let window: Rc<dyn Window> = event_loop
                    .create_window(with_surface_requirements(
                        attributes,
                        self.context.surface_requirements(),
                    ))
                    .unwrap()
                    .into();
                let mut presenter = self
                    .context
                    .create_presenter(NativeWindow::new(window), surface_options(transparent))
                    .unwrap();
                presenter.resize(64, 48).unwrap();

                assert!(
                    matches!(presenter.backend, Some(Backend::Gpu(_))),
                    "GPU setup must not silently fall back in this test"
                );

                for (width, height) in [(64, 48), (91, 63), (91, 63), (0, 0), (64, 48)] {
                    presenter.resize(width, height).unwrap();

                    if width != 0 {
                        for _ in 0..4 {
                            presenter.render_ready(draw_and_verify).unwrap();
                        }
                    }

                    assert!(
                        matches!(presenter.backend, Some(Backend::Gpu(_))),
                        "resizing or presenting unexpectedly lost the GPU"
                    );
                }

                let error = presenter
                    .render_ready::<()>(|_| Err(io::Error::other("application draw error").into()));

                assert!(
                    error
                        .unwrap_err()
                        .to_string()
                        .contains("application draw error")
                );

                assert!(matches!(presenter.backend, Some(Backend::Gpu(_))));
                windows.push(presenter);
            }

            // Losing one shared context must recover every window, preserve the
            // callback result, and execute each callback exactly once. A second
            // frame then validates the newly created software presentation path.
            self.context
                .gpu
                .as_ref()
                .unwrap()
                .borrow_mut()
                .abandon_for_test();

            for presenter in &mut windows {
                let mut calls = 0;
                let result = presenter
                    .render_ready(|canvas| {
                        calls += 1;
                        canvas.clear(Color::RED);
                        Ok(42)
                    })
                    .unwrap();
                assert_eq!((result, calls), (42, 1));
                assert!(matches!(presenter.backend, Some(Backend::Software(_))));
                presenter.render_ready(draw_and_verify).unwrap();
                // Winit rewrites cached styles, including the original GPU-only
                // flag. Check BEFORE drawing again: a next-frame repair would
                // pass a render-only test while still flashing/losing the DIB.
                presenter
                    .window
                    .winit()
                    .set_window_level(WindowLevel::AlwaysOnTop);
                assert_software_styles(
                    presenter.window.winit().as_ref(),
                    presenter.transparent,
                    true,
                );
                presenter.window.winit().set_resizable(false);
                assert_software_styles(
                    presenter.window.winit().as_ref(),
                    presenter.transparent,
                    true,
                );
                presenter.render_ready(draw_and_verify).unwrap();
                presenter.resize(80, 52).unwrap();
                presenter.render_ready(draw_and_verify).unwrap();
                presenter.resize(0, 0).unwrap();
                presenter.resize(64, 48).unwrap();
                presenter.render_ready(draw_and_verify).unwrap();
            }

            // Drop all HWNDs/resources while the event loop and display are live.
            drop(windows);

            // Cover software selected at startup as well as recovery: these
            // HWNDs have normal redirection and need no GPU recovery styles.
            self.context = RenderContext::new(
                event_loop.owned_display_handle(),
                false,
                wake_handle(event_loop.create_proxy()),
            );

            assert!(
                self.context.gpu.is_none(),
                "software preference created a GPU device"
            );

            tests::assert_frame_pacing(&self.context, event_loop, false);

            for transparent in [false, true] {
                let attributes = WindowAttributes::default()
                    .with_visible(false)
                    .with_decorations(!transparent)
                    .with_surface_size(PhysicalSize::new(64, 48));
                let window: Rc<dyn Window> = event_loop
                    .create_window(with_surface_requirements(
                        attributes,
                        self.context.surface_requirements(),
                    ))
                    .unwrap()
                    .into();
                let mut presenter = self
                    .context
                    .create_presenter(NativeWindow::new(window), surface_options(transparent))
                    .unwrap();
                presenter.resize(64, 48).unwrap();
                presenter.render_ready(draw_and_verify).unwrap();
                assert!(matches!(presenter.backend, Some(Backend::Software(_))));

                for level in [WindowLevel::AlwaysOnTop, WindowLevel::Normal] {
                    presenter.window.winit().set_window_level(level);
                    assert_software_styles(
                        presenter.window.winit().as_ref(),
                        transparent,
                        transparent,
                    );
                }

                for resizable in [false, true] {
                    presenter.window.winit().set_resizable(resizable);
                    assert_software_styles(
                        presenter.window.winit().as_ref(),
                        transparent,
                        transparent,
                    );
                }

                for visible in [true, false] {
                    presenter.window.winit().set_visible(visible);
                    assert_software_styles(
                        presenter.window.winit().as_ref(),
                        transparent,
                        transparent,
                    );
                }
            }

            self.complete.set(true);
            event_loop.exit();
        }

        fn window_event(&mut self, _: &dyn ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();

    let context = RenderContext::new(
        event_loop.owned_display_handle(),
        true,
        wake_handle(event_loop.create_proxy()),
    );

    assert!(
        context.gpu.is_some(),
        "this opt-in test requires a working hardware backend"
    );

    // The new event loop owns its handler. Share only the completion flag so
    // returning without exercising the lifecycle cannot silently pass the test.
    let complete = Rc::new(Cell::new(false));

    let smoke = Smoke {
        context,
        complete: complete.clone(),
    };

    event_loop.run_app(smoke).unwrap();
    assert!(complete.get());
}

#[cfg(target_os = "windows")]
impl Presenter {
    fn render_ready<T>(&mut self, draw: impl FnOnce(&Canvas) -> GuiResult<T>) -> GuiResult<T> {
        // Tests have no running app event loop to receive the frame-ready wake.
        // Production never sleeps here: it returns to winit until the worker's
        // single notification arrives. Bound this oracle so regressions fail.
        let timeout = Instant::now() + Duration::from_secs(2);

        while !self.frame_ready()? {
            assert!(Instant::now() < timeout, "DXGI frame admission stalled");
            thread::sleep(Duration::from_millis(1));
        }

        self.render(draw)
    }
}

#[test]
fn gpu_frames_wait_for_a_compositor_tick_and_then_skip_the_refresh_wait() {
    use crate::{
        platform::windows::present::{
            compositor_clock::CompositorClock,
            context::{gpu_sync_interval, gpu_tick_ready},
        },
        wake::WakeHandle,
    };
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU32, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};

    #[track_caller]
    fn until(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);

        while !predicate() {
            assert!(Instant::now() < deadline, "the clock worker stalled");
            thread::sleep(Duration::from_millis(1));
        }
    }

    // Without a clock nothing else paces the GPU: admission goes straight to
    // DXGI and frames wait for a refresh when presented.
    let mut tick = None;
    assert!(gpu_tick_ready(None, &mut tick));
    assert_eq!(gpu_sync_interval(None), 1);

    // An injected clock ticks whenever the test releases the next tick.
    let release = Arc::new(AtomicBool::new(false));
    let worker_release = release.clone();
    let clock = CompositorClock::start(WakeHandle::from_callback(|| {}), move |_| {
        while !worker_release.swap(false, Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(1));
        }

        WAIT_OBJECT_0 + 1
    })
    .unwrap();

    assert!(!gpu_tick_ready(Some(&clock), &mut tick));
    assert!(
        !gpu_tick_ready(Some(&clock), &mut tick),
        "checks share one wait"
    );
    release.store(true, Ordering::SeqCst);
    until(|| gpu_tick_ready(Some(&clock), &mut tick));
    // The clock already allows one frame per refresh, so DWM need not hold
    // the frame for one.
    assert_eq!(gpu_sync_interval(Some(&clock)), 0);

    // Rendering clears the tick; the next frame waits for the next one.
    tick = None;
    assert!(!gpu_tick_ready(Some(&clock), &mut tick));
    release.store(true, Ordering::SeqCst);
    until(|| gpu_tick_ready(Some(&clock), &mut tick));
    drop(clock);

    // A clock that stopped ticking falls back to DXGI pacing and refresh waits.
    let calls = Arc::new(AtomicU32::new(0));
    let worker_calls = calls.clone();
    let failing = CompositorClock::start(WakeHandle::from_callback(|| {}), move |_| {
        worker_calls.fetch_add(1, Ordering::SeqCst);
        WAIT_TIMEOUT
    })
    .unwrap();
    let mut tick = None;
    assert!(!gpu_tick_ready(Some(&failing), &mut tick));
    until(|| !failing.available());
    assert!(gpu_tick_ready(Some(&failing), &mut tick));
    assert_eq!(gpu_sync_interval(Some(&failing)), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "no retry while idle");
}
