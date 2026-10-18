//! Passive tooltip content and painting from caller-provided text and style.
//!
//! Pointer activity reports dismissal through PopupUpdate; this module does not own
//! native focus or windows. Rendering dimensions are popup-local logical units.

use crate::FontContext;
use skia_safe::{Canvas, Color, Paint, Point, Rect};
use winit::{
    cursor::CursorIcon,
    event::{ElementState, KeyEvent, MouseButton},
};

use super::{
    PopupUpdate,
    drawing::{build_paragraph, draw_popup_border, draw_popup_panel_fill, draw_popup_shadow},
};
use crate::{GuiResult, widgets::TooltipPopupRequest};

pub(super) struct TooltipPopup {
    pub(super) request: TooltipPopupRequest,
}

impl TooltipPopup {
    pub(super) fn new(request: TooltipPopupRequest) -> Self {
        Self { request }
    }

    pub(super) fn handle_cursor_moved(&mut self, _position: Point) -> PopupUpdate {
        PopupUpdate::close()
    }

    pub(super) fn handle_mouse_input(
        &mut self,
        _state: ElementState,
        _button: MouseButton,
    ) -> PopupUpdate {
        PopupUpdate::close()
    }

    pub(super) fn handle_keyboard_input(&mut self, _event: &KeyEvent) -> PopupUpdate {
        PopupUpdate::none()
    }

    pub(super) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<()> {
        let style = &self.request.style;
        canvas.clear(Color::TRANSPARENT);

        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left + style.shadow_offset.x,
                panel_rect.top + style.shadow_offset.y,
                panel_rect.width(),
                panel_rect.height(),
            ),
            style.border_radius,
            style.shadow_color,
            false,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(style.background);
        draw_popup_panel_fill(canvas, panel_rect, style.border_radius, &fill);

        draw_popup_border(
            canvas,
            panel_rect,
            style.border_radius,
            style.border_width,
            style.border,
            false,
        );

        let text_rect = Rect::from_xywh(
            style.padding_x,
            style.padding_y,
            (width - style.padding_x * 2.0).max(1.0),
            (height - style.padding_y * 2.0).max(1.0),
        );
        let paragraph = build_paragraph(
            fonts,
            &self.request.text,
            style.font_size,
            style.font_families,
            style.text,
            text_rect.width(),
        );
        paragraph.paint(canvas, Point::new(text_rect.left, text_rect.top));
        Ok(())
    }

    pub(super) fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }
}
