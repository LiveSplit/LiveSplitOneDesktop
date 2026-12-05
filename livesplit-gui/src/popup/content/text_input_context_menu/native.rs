//! No custom text context menu: the platform's text views show their own.

use crate::{
    FontContext, GuiResult,
    appearance::theme::Appearance,
    graphics::{Canvas, Color},
    host::window::anchor::PopupAnchor,
    popup::{
        PopupUpdate,
        content::{Input, PopupContent, PopupPaintInputs},
    },
};
use dpi::{LogicalSize, PhysicalPosition};

/// Has no values, so a popup of this kind cannot exist.
pub(crate) enum TextInputContextMenuPopup {}

impl TextInputContextMenuPopup {
    pub(crate) fn size_for_owner(&mut self, _: Appearance, _: Option<LogicalSize<f64>>) {
        match *self {}
    }

    pub(crate) fn placement(&self) -> (PopupAnchor, PhysicalPosition<i32>) {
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

    fn input(&mut self, _input: Input<'_>) -> PopupUpdate {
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
}
