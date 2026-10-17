//! A rounded, shadowed panel ([`Card`]) that wraps a single child, and its
//! [`CardStyle`].
//!
//! Events, focus, accessibility, frame requests, IME and cursor queries are forwarded
//! to the child. Measurement reports the available width and the child's height plus
//! padding; layout insets the child and drawing adds card chrome.

use accesskit::{ActionRequest, NodeId};
use skia_safe::{Canvas, FontMgr, Point, Rect};
use winit::cursor::CursorIcon;

use crate::{
    AccessibilityBuilder, FrameRequest, GuiResult, ImeCursorArea,
    drawing::draw_round_rect_stroke,
    widgets::{Insets, Widget, WidgetEvent, WidgetMeasure, WidgetUpdate},
};

#[derive(Clone)]
pub struct CardStyle {
    pub fill: skia_safe::Color,
    pub border: skia_safe::Color,
    pub shadow: skia_safe::Color,
    pub border_radius: f32,
    pub border_width: f32,
    pub padding: Insets,
    pub shadow_offset: Point,
}

impl Default for CardStyle {
    fn default() -> Self {
        crate::theme::card_style()
    }
}

pub struct Card<Message> {
    style: CardStyle,
    child: Box<dyn Widget<Message>>,
    rect: Rect,
    content_rect: Rect,
}

impl<Message> Card<Message> {
    pub fn new<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self::with_style(child, CardStyle::default())
    }

    pub fn with_style<W>(child: W, style: CardStyle) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            style,
            child: Box::new(child),
            rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
        }
    }
}

impl<Message> Widget<Message> for Card<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        self.child.handle_event(event)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.child.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        self.child.handle_accessibility_action(path, request)
    }

    fn has_focus(&self) -> bool {
        self.child.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.child.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.child.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.child.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.child.advance_focus_within(backwards)
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.child.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child.frame_request()
    }

    fn measure(
        &mut self,
        font_manager: &FontMgr,
        available_width: f32,
    ) -> GuiResult<WidgetMeasure> {
        let content_width =
            (available_width - self.style.padding.left - self.style.padding.right).max(0.0);
        let child = self.child.measure(font_manager, content_width)?;
        Ok(WidgetMeasure {
            width: available_width,
            height: child.height + self.style.padding.top + self.style.padding.bottom,
        })
    }

    fn layout(&mut self, font_manager: &FontMgr, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        self.content_rect = Rect::from_xywh(
            rect.left + self.style.padding.left,
            rect.top + self.style.padding.top,
            (rect.width() - self.style.padding.left - self.style.padding.right).max(0.0),
            (rect.height() - self.style.padding.top - self.style.padding.bottom).max(0.0),
        );
        self.child.layout(font_manager, self.content_rect)
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        caret_visible: bool,
    ) -> GuiResult<()> {
        let mut shadow = skia_safe::Paint::default();
        shadow.set_anti_alias(true);
        shadow.set_color(self.style.shadow);
        canvas.draw_round_rect(
            Rect::from_xywh(
                self.rect.left + self.style.shadow_offset.x,
                self.rect.top + self.style.shadow_offset.y,
                self.rect.width(),
                self.rect.height(),
            ),
            self.style.border_radius,
            self.style.border_radius,
            &shadow,
        );

        let mut fill = skia_safe::Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(self.style.fill);
        canvas.draw_round_rect(
            self.rect,
            self.style.border_radius,
            self.style.border_radius,
            &fill,
        );

        let mut border = skia_safe::Paint::default();
        border.set_anti_alias(true);
        border.set_style(skia_safe::paint::Style::Stroke);
        border.set_stroke_width(self.style.border_width);
        border.set_color(self.style.border);
        draw_round_rect_stroke(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.border_width,
            &border,
        );

        self.child.draw(canvas, font_manager, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.child.cursor_icon()
    }
}
