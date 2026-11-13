//! Native presentation integration checks; pure primitives have their own tests.
//!
//! Cases using real Windows resources retain their explicit desktop opt-in. The
//! GPU pacing policy runs everywhere against a compositor clock with injected
//! ticks.
use crate::{
    graphics::text::TextAntialiasing,
    platform::windows::present::{context::*, window_hwnd},
    presentation::SurfaceOptions,
};
use std::{
    cell::Cell,
    io, thread,
    time::{Duration, Instant},
};

// Observes winit's window destruction notifications, which the windowing
// contract does not carry; the Win32 backend destroys windows synchronously
// when their last owner drops, so it has no separate notification to check.
#[cfg(winit_backend)]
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
    use crate::{
        WindowDefinition, WindowId, WindowKey, WindowLevel,
        application::tests,
        graphics::{AlphaType, Color, ColorType, ImageInfo, Paint, Rect},
        platform::{
            backend::{self, EventLoop, OwnedDisplay},
            windowing::{EventHandler, EventLoopOps, WindowEvent, WindowSpec},
        },
    };
    use dpi::PhysicalSize;

    /// The key of the test's windows; the test has no application.
    const TEST_WINDOW: WindowKey = WindowKey::new(1);

    /// A hidden 64x48 test window for `context`.
    #[track_caller]
    fn test_window(
        event_loop: &EventLoop,
        context: &RenderContext,
        decorations: bool,
    ) -> NativeWindow {
        let definition = WindowDefinition::new(TEST_WINDOW, "Skia presentation test")
            .surface_size(PhysicalSize::new(64, 48))
            .decorations(decorations);

        event_loop
            .create_window(&WindowSpec {
                definition: &definition,
                owner: None,
                transparent: false,
                surface: context.surface_requirements(),
            })
            .unwrap()
    }

    #[track_caller]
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

    #[track_caller]
    fn assert_software_styles(window: &NativeWindow, transparent: bool, layered: bool) {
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
        /// A second display connection, for the software context the test
        /// creates halfway through.
        display: Option<OwnedDisplay>,
        complete: Rc<Cell<bool>>,
    }
    impl EventHandler for Smoke {
        fn resumed(&mut self, _: &EventLoop) {}

        fn surfaces_lost(&mut self) {}

        fn about_to_wait(&mut self, _: &EventLoop) {}

        fn wake(&mut self, _: &EventLoop) {}

        fn key_binding(&mut self, _: &EventLoop, _: WindowId, _: &str) {}

        fn window_event(&mut self, _: &EventLoop, _: WindowId, _: WindowEvent) {}

        fn surfaces_ready(&mut self, event_loop: &EventLoop) {
            tests::assert_frame_pacing(&self.context, event_loop, true);
            let mut windows = Vec::new();

            for transparent in [false, true] {
                let window = test_window(event_loop, &self.context, !transparent);
                let mut presenter = self
                    .context
                    .create_presenter(window, surface_options(transparent))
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
                presenter.window.set_window_level(WindowLevel::AlwaysOnTop);
                assert_software_styles(&presenter.window, presenter.transparent, true);
                // Only winit rewrites the styles when resizability changes;
                // the windowing contract has no such request.
                #[cfg(winit_backend)]
                {
                    presenter.window.winit().set_resizable(false);
                    assert_software_styles(&presenter.window, presenter.transparent, true);
                }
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
                self.display
                    .take()
                    .expect("the lifecycle switches to software once"),
                false,
                event_loop.waker(),
            );

            assert!(
                self.context.gpu.is_none(),
                "software preference created a GPU device"
            );

            tests::assert_frame_pacing(&self.context, event_loop, false);

            for transparent in [false, true] {
                let window = test_window(event_loop, &self.context, !transparent);
                let mut presenter = self
                    .context
                    .create_presenter(window, surface_options(transparent))
                    .unwrap();
                presenter.resize(64, 48).unwrap();
                presenter.render_ready(draw_and_verify).unwrap();
                assert!(matches!(presenter.backend, Some(Backend::Software(_))));

                for level in [WindowLevel::AlwaysOnTop, WindowLevel::Normal] {
                    presenter.window.set_window_level(level);
                    assert_software_styles(&presenter.window, transparent, transparent);
                }

                // See above: only winit rewrites styles for resizability.
                #[cfg(winit_backend)]
                for resizable in [false, true] {
                    presenter.window.winit().set_resizable(resizable);
                    assert_software_styles(&presenter.window, transparent, transparent);
                }

                for visible in [true, false] {
                    presenter.window.set_visible(visible);
                    assert_software_styles(&presenter.window, transparent, transparent);
                }
            }

            self.complete.set(true);
            event_loop.exit();
        }
    }

    // The event loop owns its handler. Share only the completion flag so
    // returning without exercising the lifecycle cannot silently pass the test.
    let complete = Rc::new(Cell::new(false));

    backend::run_on_test_thread(|startup| {
        let context = RenderContext::new(startup.display.clone(), true, startup.wake);

        assert!(
            context.gpu.is_some(),
            "this opt-in test requires a working hardware backend"
        );

        Ok(Smoke {
            context,
            display: Some(startup.display),
            complete: complete.clone(),
        })
    })
    .unwrap();
    assert!(complete.get());
}

#[cfg(target_os = "windows")]
impl Presenter {
    #[track_caller]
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
    use windows_sys::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::WaitForSingleObject,
    };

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

    // An injected clock ticks whenever the test releases the next tick. It
    // waits on the clock's stop event meanwhile, and gives up after a bound:
    // a failed assertion drops the clock before releasing a tick, and the
    // drop joins the worker, which must then end instead of hanging the test.
    const POLL_MS: u32 = 1;
    const GIVE_UP_AFTER: Duration = Duration::from_secs(10);
    let release = Arc::new(AtomicBool::new(false));
    let worker_release = release.clone();
    let clock = CompositorClock::start(WakeHandle::from_callback(|| {}), move |stop| {
        let deadline = Instant::now() + GIVE_UP_AFTER;

        while !worker_release.swap(false, Ordering::SeqCst) {
            // SAFETY: The clock keeps its stop event alive while its worker
            // waits.
            if unsafe { WaitForSingleObject(stop, POLL_MS) } == WAIT_OBJECT_0 {
                return WAIT_OBJECT_0;
            }

            if Instant::now() >= deadline {
                return WAIT_TIMEOUT;
            }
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
