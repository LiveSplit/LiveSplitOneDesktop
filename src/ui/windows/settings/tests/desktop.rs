//! Native Settings pointer/scroll redraw regression.
//!
//! This fixture owns its hidden Windows event loop and must run alone with an
//! available desktop. Windowless preference behavior is tested separately.

use crate::ui::{editor_controls::EditorControls, windows::settings::*};
use livesplit_gui::{
    WindowPresentation,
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
        run_with_hidden_window,
    };
    use std::{cell::Cell, rc::Rc};

    // The GUI owns the event loop now. Keep the completion flag outside it so
    // an early event-loop exit cannot pass without exercising hover and
    // scrolling.
    let complete = Rc::new(Cell::new(false));
    let completed = complete.clone();

    run_with_hidden_window(move |window| {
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
            &EditorControls::for_tests(),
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
                window,
            });

            if i != 0 {
                assert!(!update.needs_redraw, "unchanged hover requested a frame");
            }
        }

        assert!(
            settings
                .handle_event(Event::MouseWheel {
                    delta: &MouseScrollDelta::wheel_steps(0.0, -1.0),
                    phase: TouchPhase::Moved,
                    source: ScrollSource::Unknown,
                })
                .needs_redraw,
            "actual scrolling must still request a frame"
        );

        completed.set(true);
    })
    .unwrap();
    assert!(complete.get());
}
