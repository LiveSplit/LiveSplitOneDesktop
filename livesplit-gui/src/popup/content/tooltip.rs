//! Passive tooltip content and painting from caller-provided text and style.
//!
//! Pointer activity reports dismissal through PopupUpdate; this module does not own
//! native focus or windows. Rendering dimensions are popup-local logical units.

use crate::{
    AccessibilityBuilder, ClickSettings, FontContext, GuiResult,
    accessibility::rect_to_accesskit,
    accesskit::{Node, NodeId, Role},
    appearance::theme::Appearance,
    graphics::{Canvas, Color, Paint, Point, Rect},
    interaction::events::{CursorIcon, ElementState, KeyEvent, MouseButton},
    popup::{
        PopupUpdate,
        content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        drawing::{
            build_paragraph, clip_to_popup_panel, draw_popup_border, draw_popup_panel_fill,
            draw_popup_shadow, material::PopupSurface,
        },
    },
    widgets::TooltipPopupRequest,
};
use dpi::LogicalSize;

pub(crate) struct TooltipPopup {
    pub(crate) request: TooltipPopupRequest,
}

impl PopupContent for TooltipPopup {
    fn panel_fill(&self, _appearance: Appearance) -> Color {
        self.request.style.background
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(
            self.request.logical_width.max(1.0),
            self.request.logical_height.max(1.0),
        )
    }

    fn handle_cursor_moved(&mut self, position: Point, _window: &crate::Window) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    /// The help text, for a screen reader that reads the tooltip window. It
    /// offers no actions: a tooltip only explains what it was opened for.
    fn accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        _inputs: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        let mut node = Node::new(Role::Tooltip);
        node.set_label(self.request.text.as_str());
        node.set_bounds(rect_to_accesskit(Rect::from_wh(
            self.request.logical_width as f32,
            self.request.logical_height as f32,
        )));
        vec![builder.push_node(&[], node, Vec::new())]
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _position: Option<Point>,
        _click_settings: ClickSettings,
        _source: Option<&dyn crate::TextDragSource>,
    ) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        Self::handle_keyboard_input(self, event)
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        _caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        Self::render(
            self,
            canvas,
            fonts,
            width,
            height,
            PopupSurface {
                chrome: paint.chrome,
                appearance: paint.appearance,
                material: paint.material,
            },
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        Self::cursor_icon(self)
    }
}

impl TooltipPopup {
    pub(crate) fn new(request: TooltipPopupRequest) -> Self {
        Self { request }
    }

    pub(crate) fn handle_cursor_moved(&mut self, _position: Point) -> PopupUpdate {
        PopupUpdate::close()
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        _state: ElementState,
        _button: MouseButton,
    ) -> PopupUpdate {
        PopupUpdate::close()
    }

    pub(crate) fn handle_keyboard_input(&mut self, _event: &KeyEvent) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// The surface's appearance decides only whether the tooltip paints its
    /// own panel over a native material (in high contrast); its colors come
    /// from the request's style, as does the material's theme.
    pub(crate) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        surface: PopupSurface,
    ) -> GuiResult<()> {
        let style = &self.request.style;
        canvas.clear(Color::TRANSPARENT);

        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        let radius = surface.chrome.radius(style.border_radius);
        let _panel = clip_to_popup_panel(canvas, panel_rect, radius);
        let backdrop = surface.backdrop_for(style.background);
        let material = surface.material;

        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left + style.shadow_offset.x,
                panel_rect.top + style.shadow_offset.y,
                panel_rect.width(),
                panel_rect.height(),
            ),
            radius,
            style.shadow_color,
            surface.chrome.shadow(false),
            material,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(style.background);
        draw_popup_panel_fill(canvas, panel_rect, radius, &fill, backdrop);

        draw_popup_border(
            canvas,
            panel_rect,
            radius,
            style.border_width,
            style.border,
            surface.chrome.border,
            backdrop,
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

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }
}
