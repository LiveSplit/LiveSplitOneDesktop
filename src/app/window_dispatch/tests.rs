//! Windowless application-wide redraw publication through a borrowed content view.
//!
//! The fixture changes geometry without native windows; shared layout/persistence
//! and platform resize policy are deliberately outside this adapter regression.

use crate::app::window_dispatch::*;
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, GuiResult, ImeCursorArea,
    WindowDefinition, WindowKey, WindowPresentation,
    skia_safe::{Canvas, Rect},
    widgets::RenderState,
    winit::{
        dpi::LogicalSize,
        window::{Theme, WindowAttributes},
    },
};

struct View {
    size: LogicalSize<f64>,
}
impl WindowPresentation for View {
    fn render(
        &mut self,
        _: &Canvas,
        _: &FontContext,
        _: f32,
        _: f32,
        _: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        Ok(None)
    }

    fn ime_allowed(&self) -> bool {
        false
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }

    fn resized(&mut self, size: LogicalSize<f64>, _: f64) -> bool {
        let changed = self.size != size;
        self.size = size;
        changed
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, scale: f64) -> bool {
        self.resized(size, scale)
    }
}
impl WindowContent for View {
    fn definition(&self, _: Option<Theme>) -> WindowDefinition {
        WindowDefinition::new(WindowKey::new(1), WindowAttributes::default())
    }

    fn accessibility_tree(
        &mut self,
        title: &str,
        _: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        Ok(AccessibilityBuilder::new(title, Rect::from_wh(width, height)).finish(Vec::new()))
    }
}
impl WindowWidget for View {
    type Command = AboutWindowCommand;

    fn handle_event(&mut self, _: WidgetEvent<'_>) -> WidgetUpdate<Self::Command> {
        WidgetUpdate::none()
    }

    fn handle_accessibility_action(
        &mut self,
        _: &[usize],
        _: &ActionRequest,
    ) -> WidgetUpdate<Self::Command> {
        WidgetUpdate::none()
    }
}

#[test]
fn geometry_changes_retain_application_redraw_without_clearing_an_existing_request() {
    // Both callbacks can change shared logical layout. A native owner redraw
    // alone would leave another open editor showing the old shared geometry.
    for scale_change in [false, true] {
        let mut view = View {
            size: LogicalSize::new(640.0, 480.0),
        };

        let next = LogicalSize::new(320.0, 240.0);
        let update = |content: &mut RoutedContent<'_>| {
            if scale_change {
                content.scale_factor_changed(next, 2.0)
            } else {
                content.resized(next, 1.0)
            }
        };

        let mut redraw = false;
        assert!(update(&mut RoutedContent {
            window: &mut view,
            redraw: &mut redraw
        }));
        assert!(redraw);
        redraw = false;
        assert!(!update(&mut RoutedContent {
            window: &mut view,
            redraw: &mut redraw
        }));
        assert!(!redraw);
        redraw = true;
        assert!(!update(&mut RoutedContent {
            window: &mut view,
            redraw: &mut redraw
        }));
        assert!(redraw);
    }
}
