use std::time::Instant;

mod info_window;
mod main_window;

use livesplit_gui::{
    AccessibilityTreeState, GuiResult, ImeCursorArea, WindowDefinition, WindowKey,
    accesskit::ActionRequest,
    skia_safe::{Canvas, FontMgr},
    widgets::{WidgetEvent, WidgetUpdate},
    winit::window::CursorIcon,
};

pub use info_window::InfoWindow;
pub use main_window::MainWindow;

pub const MAIN_WINDOW_KEY: WindowKey = WindowKey::new(1);
pub const INFO_WINDOW_KEY: WindowKey = WindowKey::new(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppCommand {
    OpenWindow(WindowKey),
}

pub trait WindowWidget {
    fn definition(&self) -> WindowDefinition;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<AppCommand>;

    fn next_frame_at(&self) -> Option<Instant> {
        None
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        width: f32,
        height: f32,
        caret_visible: bool,
    ) -> GuiResult<()>;

    fn ime_allowed(&self) -> bool {
        false
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }

    fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }

    fn accessibility_tree(
        &mut self,
        _window_title: &str,
        _font_manager: &FontMgr,
        _width: f32,
        _height: f32,
    ) -> GuiResult<AccessibilityTreeState>;

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<AppCommand>;
}
