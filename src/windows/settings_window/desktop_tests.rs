//! Native Settings pointer/scroll redraw regression.
//!
//! This fixture owns its hidden Windows event loop and must run alone with an
//! available desktop. Windowless preference behavior is tested separately.

use crate::windows::settings_window::*;
use livesplit_gui::{
    PopupCommandQueue, WindowPresentation,
    graphics::text::FontMgr,
    theme::{Appearance, LiveAppearance},
    widgets::RenderState,
};

#[cfg(all(test, target_os = "windows"))]
#[test]
#[ignore = "requires a Windows desktop"]
fn settings_pointer_movement_only_redraws_visual_changes() {
    use livesplit_gui::{
        graphics::{Point, surfaces},
        input::{MouseScrollDelta, ScrollSource, TouchPhase},
        winit::{
            application::ApplicationHandler,
            event::WindowEvent,
            event_loop::{ActiveEventLoop, EventLoop},
            platform::windows::EventLoopBuilderExtWindows,
            window::WindowId,
        },
    };

    use std::{cell::Cell, rc::Rc};
    struct Probe {
        complete: Rc<Cell<bool>>,
    }
    impl ApplicationHandler for Probe {
        fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
            let native = event_loop
                .create_window(WindowAttributes::default().with_visible(false))
                .unwrap();

            let mut settings = SettingsWindow::new(
                HotkeyConfig::default(),
                SettingsWindowLanguageInputs {
                    selected: Some(Lang::English),
                    automatic: AutomaticLanguage::new(|| Lang::English),
                },
                SettingsWindowThemeInputs {
                    selected: ThemePreference::Automatic,
                    appearance: LiveAppearance::new(Appearance::Dark).reader(),
                },
                false,
                false,
                true,
                None,
                &PopupCommandQueue::new().producer(),
            );

            let fonts = FontContext::new(FontMgr::new());
            let mut surface = surfaces::raster_n32_premul((520, 540)).unwrap();
            let canvas = surface.canvas();
            settings
                .render(
                    canvas,
                    &fonts,
                    520.0,
                    540.0,
                    RenderState {
                        selection_active: true,
                        caret_visible: true,
                        pointer_position: None,
                    },
                )
                .unwrap();

            // Moving through an unchanged portion of the scroll panel must not
            // repaint every hotkey button. The initial entry may change hover.
            for i in 0..101 {
                let update = settings.handle_event(Event::CursorMoved {
                    position: Point::new(250.0 + i as f32 * 0.1, 180.0),
                    window: native.as_ref(),
                });

                if i != 0 {
                    assert!(!update.needs_redraw, "unchanged hover requested a frame");
                }
            }

            assert!(
                settings
                    .handle_event(Event::MouseWheel {
                        delta: &MouseScrollDelta::LineDelta(0.0, -1.0),
                        phase: TouchPhase::Moved,
                        source: ScrollSource::Unknown,
                    })
                    .needs_redraw,
                "actual scrolling must still request a frame"
            );

            self.complete.set(true);
            event_loop.exit();
        }

        fn window_event(&mut self, _: &dyn ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let event_loop = EventLoop::builder().with_any_thread(true).build().unwrap();
    // Winit owns the handler now. Keep the completion flag outside it so an
    // early event-loop exit cannot pass without exercising hover and scrolling.
    let complete = Rc::new(Cell::new(false));
    let probe = Probe {
        complete: complete.clone(),
    };

    event_loop.run_app(probe).unwrap();
    assert!(complete.get());
}
