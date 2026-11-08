//! No custom text context menu: the platform's text views show their own.

use crate::{
    ClickSettings, FontContext, GuiResult,
    platform::popup::PopupHandle,
    popup_runtime::{
        PopupUpdate,
        content::{PopupContent, PopupPaintInputs},
    },
    theme::Appearance,
};
use skia_safe::{Canvas, Color, Point};
use winit::{
    cursor::CursorIcon,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton},
};

/// Has no values, so a popup of this kind cannot exist.
pub(crate) enum TextInputContextMenuPopup {}

impl TextInputContextMenuPopup {
    pub(crate) fn screen_position(&self) -> PhysicalPosition<i32> {
        match *self {}
    }

    pub(crate) fn logical_position(&self) -> Point {
        match *self {}
    }

    pub(crate) fn native_owner(&self) -> Option<PopupHandle> {
        match *self {}
    }
}

impl PopupContent for TextInputContextMenuPopup {
    fn panel_fill(&self, _appearance: Appearance) -> Color {
        match *self {}
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        match *self {}
    }

    fn handle_cursor_moved(&mut self, _position: Point) -> PopupUpdate {
        match *self {}
    }

    fn handle_mouse_input(
        &mut self,
        _state: ElementState,
        _button: MouseButton,
        _click_settings: ClickSettings,
    ) -> PopupUpdate {
        match *self {}
    }

    fn render(
        &mut self,
        _canvas: &Canvas,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
        _caret_visible: bool,
        _paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        match *self {}
    }

    fn cursor_icon(&self) -> CursorIcon {
        match *self {}
    }
}
