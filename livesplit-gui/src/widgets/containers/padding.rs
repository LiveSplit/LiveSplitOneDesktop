//! A wrapper that insets its single child by fixed padding on each side.
//!
//! Events, focus, accessibility, frame requests, IME and cursor queries are forwarded
//! to the child. Measurement and layout apply the configured insets.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{Event, Insets, Measure, TabStart, Update, Widget},
};
use accesskit::{ActionRequest, NodeId};

pub struct Padding<Message> {
    insets: Insets,
    child: Box<dyn Widget<Message>>,
    rect: Rect,
    content_rect: Rect,
}

impl<Message> Padding<Message> {
    pub fn new<W>(insets: Insets, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            insets,
            child: Box::new(child),
            rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
        }
    }
}

impl<Message> Widget<Message> for Padding<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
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
        let child = self.child.measure(
            fonts,
            (available_width - self.insets.left - self.insets.right).max(0.0),
        )?;
        Ok(Measure {
            width: child.width + self.insets.left + self.insets.right,
            height: child.height + self.insets.top + self.insets.bottom,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;

        self.content_rect = Rect::from_xywh(
            rect.left + self.insets.left,
            rect.top + self.insets.top,
            (rect.width() - self.insets.left - self.insets.right).max(0.0),
            (rect.height() - self.insets.top - self.insets.bottom).max(0.0),
        );

        self.child.layout(fonts, self.content_rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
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
