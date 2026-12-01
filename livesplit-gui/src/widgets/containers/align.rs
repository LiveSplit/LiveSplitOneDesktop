//! Alignment enums and the [`Align`] wrapper that positions a single child inside its
//! rectangle.
//!
//! [`VerticalAlign`] is also used by [`crate::widgets::containers::flex::row::Row`] and the shared flex layout
//! engine; [`HorizontalAlign`] configures [`Align`].

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{Event, Measure, TabStart, Update, Widget},
};
use accesskit::{ActionRequest, NodeId};

#[derive(Clone, Copy)]
pub enum HorizontalAlign {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy)]
pub enum VerticalAlign {
    Start,
    Center,
    End,
    Stretch,
}

pub struct Align<Message> {
    horizontal: HorizontalAlign,
    vertical: VerticalAlign,
    child: Box<dyn Widget<Message>>,
    rect: Rect,
}

impl<Message> Align<Message> {
    pub fn new<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            horizontal: HorizontalAlign::Start,
            vertical: VerticalAlign::Start,
            child: Box::new(child),
            rect: Rect::new_empty(),
        }
    }

    pub fn horizontal(mut self, horizontal: HorizontalAlign) -> Self {
        self.horizontal = horizontal;
        self
    }

    pub fn vertical(mut self, vertical: VerticalAlign) -> Self {
        self.vertical = vertical;
        self
    }

    pub fn center<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self::new(child)
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center)
    }
}

impl<Message> Widget<Message> for Align<Message> {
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
        self.child.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_measure = self.child.measure(fonts, rect.width())?;

        let child_width = match self.horizontal {
            HorizontalAlign::Stretch => rect.width(),
            _ => child_measure.width.min(rect.width()),
        };

        let child_height = match self.vertical {
            VerticalAlign::Stretch => rect.height(),
            _ => child_measure.height.min(rect.height()),
        };

        let child_left = match self.horizontal {
            HorizontalAlign::Start | HorizontalAlign::Stretch => rect.left,
            HorizontalAlign::Center => rect.left + ((rect.width() - child_width) * 0.5).max(0.0),
            HorizontalAlign::End => rect.right - child_width,
        };

        let child_top = match self.vertical {
            VerticalAlign::Start | VerticalAlign::Stretch => rect.top,
            VerticalAlign::Center => rect.top + ((rect.height() - child_height) * 0.5).max(0.0),
            VerticalAlign::End => rect.bottom - child_height,
        };

        self.child.layout(
            fonts,
            Rect::from_xywh(child_left, child_top, child_width, child_height),
        )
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
