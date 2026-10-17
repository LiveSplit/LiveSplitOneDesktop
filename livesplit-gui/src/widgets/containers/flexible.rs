//! A wrapper that attaches flex properties (grow, shrink, minimum size) to its child.
//!
//! Parent flex containers read [`Widget::flex_properties`] when laying out their
//! children. Events, focus, accessibility, frame requests, IME and cursor queries are
//! forwarded to the child.

use accesskit::{ActionRequest, NodeId};
use skia_safe::{Canvas, FontMgr, Rect};
use winit::cursor::CursorIcon;

use crate::{
    AccessibilityBuilder, FrameRequest, GuiResult, ImeCursorArea,
    widgets::{FlexProperties, Widget, WidgetEvent, WidgetMeasure, WidgetUpdate},
};

pub struct Flexible<Message> {
    child: Box<dyn Widget<Message>>,
    flex: FlexProperties,
}

impl<Message> Flexible<Message> {
    pub fn new<W>(child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            child: Box::new(child),
            flex: FlexProperties::default(),
        }
    }

    pub fn grow(mut self, grow: f32) -> Self {
        self.flex.grow = Some(grow.max(0.0));
        self
    }

    pub fn shrink(mut self, shrink: f32) -> Self {
        self.flex.shrink = Some(shrink.max(0.0));
        self
    }

    pub fn min_width(mut self, min_width: f32) -> Self {
        self.flex.min_width = Some(min_width.max(0.0));
        self
    }

    pub fn min_height(mut self, min_height: f32) -> Self {
        self.flex.min_height = Some(min_height.max(0.0));
        self
    }
}

impl<Message> Widget<Message> for Flexible<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        self.flex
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
        self.child.measure(font_manager, available_width)
    }

    fn layout(&mut self, font_manager: &FontMgr, rect: Rect) -> GuiResult<()> {
        self.child.layout(font_manager, rect)
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        caret_visible: bool,
    ) -> GuiResult<()> {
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
