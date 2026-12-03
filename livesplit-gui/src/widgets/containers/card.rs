//! A rounded, shadowed panel ([`Card`]) that wraps a single child, and its
//! [`CardStyle`].
//!
//! Events, focus, accessibility, frame requests, IME and cursor queries are forwarded
//! to the child. Measurement reports the available width and the child's height plus
//! padding; layout insets the child and drawing adds card chrome.
//!
//! Callers supply the child and style; the shared style data and palette policy
//! live elsewhere. The child and its forwarded operations remain on the UI thread.

pub use crate::appearance::styles::CardStyle;
use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    appearance::styles::SurfaceStyle,
    graphics::{Canvas, Paint, Point, Rect, drawing::draw_round_rect_stroke, paint},
    interaction::events::CursorIcon,
    widgets::{Event, Measure, TabStart, Update, Widget},
};
use accesskit::{ActionRequest, NodeId};

pub struct Card<Message> {
    style: SurfaceStyle<CardStyle>,
    child: Box<dyn Widget<Message>>,
    rect: Rect,
    content_rect: Rect,
}

impl<Message> Card<Message> {
    pub fn with_style<W>(child: W, style: impl Into<SurfaceStyle<CardStyle>>) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            style: style.into(),
            child: Box::new(child),
            rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
        }
    }
}

impl<Message> Widget<Message> for Card<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        builder.with_text_surface(Some(self.style.fill), self.rect, |b| {
            self.child.append_accessibility(b, path, nodes)
        });
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        self.child.handle_accessibility_action(path, request)
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.child.set_viewport(viewport);
    }

    fn captures_pointer(&self) -> bool {
        self.child.captures_pointer()
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.child.tab_start()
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

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let content_width =
            (available_width - self.style.padding.left - self.style.padding.right).max(0.0);
        let child = self.child.measure(fonts, content_width)?;
        Ok(Measure {
            width: available_width,
            height: child.height + self.style.padding.top + self.style.padding.bottom,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;

        self.content_rect = Rect::from_xywh(
            rect.left + self.style.padding.left,
            rect.top + self.style.padding.top,
            (rect.width() - self.style.padding.left - self.style.padding.right).max(0.0),
            (rect.height() - self.style.padding.top - self.style.padding.bottom).max(0.0),
        );

        self.child.layout(fonts, self.content_rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        let mut shadow = Paint::default();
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

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(self.style.fill);

        canvas.draw_round_rect(
            self.rect,
            self.style.border_radius,
            self.style.border_radius,
            &fill,
        );

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(paint::Style::Stroke);
        border.set_stroke_width(self.style.border_width);
        border.set_color(self.style.border);

        draw_round_rect_stroke(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.border_width,
            &border,
        );

        self.child.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.child.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.child.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.child.cursor_icon()
    }
}
