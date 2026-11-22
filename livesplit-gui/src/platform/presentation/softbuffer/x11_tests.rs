//! Opt-in X11 surface readback; pure conversion tests live in render_primitives.
//!
//! Run this one ignored case per process on a desktop with both required visuals.
//! The fixture owns its event loop and native resources; no production readback or
//! alpha-policy change is implemented here.

use crate::{
    graphics::{Color, Paint, Rect},
    platform::{backend::NativeWindow, presentation::softbuffer::*},
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::x11::EventLoopBuilderExtX11,
    window::{Window, WindowAttributes, WindowId},
};

// Native readback is the oracle here: an in-memory test of prepare_pixels alone
// cannot detect a mismatch between X11's actual window depth and our policy.
// Keep this separate from other native tests because winit allows only one event
// loop per process. Ordinary headless tests still exercise Wayland and XRGB
// conversion in pixels.rs without needing an X server.
#[test]
#[ignore = "requires an X11 desktop with depth-24 RGB and depth-32 alpha visuals"]
fn x11_argb_and_xrgb_native_pixels() {
    struct Case {
        presenter: Presenter,
        expected: [u32; 3],
        done: bool,
    }
    struct Probe {
        context: Context<OwnedDisplay>,
        cases: Vec<Case>,
        complete: Rc<Cell<bool>>,
        started: Instant,
    }

    impl ApplicationHandler for Probe {
        fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
            for (native_alpha, preserve_alpha, expected) in [
                (true, true, [0xff11_2233, 0x8080_0000, 0]),
                (false, false, [0x0011_2233, 0x0080_0000, 0]),
                (true, false, [0xff11_2233, 0xff80_0000, 0xff00_0000]),
            ] {
                let window: Rc<dyn Window> = event_loop
                    .create_window(
                        WindowAttributes::default()
                            .with_title("X11 native alpha regression")
                            .with_decorations(false)
                            .with_transparent(native_alpha)
                            .with_surface_size(PhysicalSize::new(64, 32)),
                    )
                    .unwrap()
                    .into();
                let mut presenter = Presenter::new(
                    &self.context,
                    NativeWindow::new(window),
                    false,
                    preserve_alpha,
                )
                .unwrap();

                assert_eq!(
                    presenter.surface.uses_alpha(),
                    native_alpha,
                    "the test requires both native RGB and ARGB visuals"
                );

                presenter.resize(64, 32).unwrap();
                self.cases.push(Case {
                    presenter,
                    expected,
                    done: false,
                });
            }
        }

        fn window_event(
            &mut self,
            event_loop: &dyn ActiveEventLoop,
            id: WindowId,
            event: WindowEvent,
        ) {
            if !matches!(event, WindowEvent::RedrawRequested) {
                return;
            }

            let Some(case) = self.cases.iter_mut().find(|case| {
                case.presenter.window.winit().id() == id
                    && !case.done
                    && case.presenter.window.winit().is_visible() == Some(true)
            }) else {
                return;
            };
            // Tiling window managers can override the requested size. Readback
            // uses the native window's row stride, so render at that same size
            // rather than making this test depend on a particular WM's sizing.
            let size = case.presenter.window.surface_size();
            assert!(size.width >= 24 && size.height >= 8);
            case.presenter.resize(size.width, size.height).unwrap();
            case.presenter
                .render_frame(|canvas, _age| {
                    canvas.clear(Color::TRANSPARENT);
                    let mut paint = Paint::default();
                    paint.set_color(Color::from_rgb(17, 34, 51));
                    canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 8.0, 8.0), &paint);
                    paint.set_color(Color::from_argb(128, 255, 0, 0));
                    canvas.draw_rect(Rect::from_xywh(8.0, 0.0, 8.0, 8.0), &paint);
                    Ok(())
                })
                .unwrap();
            // GetImage is ordered after PutImage / ShmPutImage on softbuffer's
            // existing connection. It verifies the actual submitted alpha and
            // channels, including a fully clear region, rather than the canvas
            // or a pre-conversion buffer. Readback is test-only.
            let pixels = case.presenter.surface.fetch().unwrap();
            let row = 2 * size.width as usize;
            let mut samples = [pixels[row + 2], pixels[row + 10], pixels[row + 18]];
            if !case.presenter.surface.uses_alpha() {
                // X11's ZPixmap format leaves bits above the drawable depth
                // undefined. A depth-24 window can read back 0xff in the
                // padding byte on XWayland. Depth-32 visuals own all four
                // bytes, including alpha when the renderer forces opacity.
                const RGB_CHANNELS: u32 = 0x00ff_ffff;
                samples = samples.map(|pixel| pixel & RGB_CHANNELS);
            }

            assert_eq!(
                samples, case.expected,
                "native alpha contract: {:?}",
                case.presenter.pixel_alpha
            );

            case.done = true;

            if self.cases.iter().all(|case| case.done) {
                self.complete.set(true);
                event_loop.exit();
            }
        }

        fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
            let now = Instant::now();

            assert!(
                now - self.started < Duration::from_secs(10),
                "X11 window mapping timed out"
            );

            for case in &self.cases {
                if !case.done && case.presenter.window.winit().is_visible() == Some(true) {
                    case.presenter.window.request_redraw();
                }
            }

            event_loop.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(20)));
        }
    }

    let event_loop = EventLoop::builder()
        .with_x11()
        .with_any_thread(true)
        .build()
        .unwrap();
    let complete = Rc::new(Cell::new(false));

    let probe = Probe {
        context: Context::new(event_loop.owned_display_handle()).unwrap(),
        cases: Vec::new(),
        complete: complete.clone(),
        started: Instant::now(),
    };

    event_loop.run_app(probe).unwrap();
    assert!(complete.get(), "native pixel checks did not complete");
}
