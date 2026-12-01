//! A flex container that wraps its children onto new lines when they no longer fit.
//!
//! Measurement uses [`measure_wrap`] on the children's measured sizes; layout uses
//! the shared Taffy flex engine in [`super::flex_layout`].

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{
        Event, Measure, TabStart, Update, Widget, WrapLayoutStyle,
        containers::{
            child_dispatch::{self, ChildEventRouter},
            flex::layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
        },
        measure_wrap,
    },
};
use accesskit::{ActionRequest, NodeId};

pub struct Wrap<Message> {
    children: Vec<Box<dyn Widget<Message>>>,
    style: WrapLayoutStyle,
    rect: Rect,
    layout_cache: FlexLayoutCache,
    event_router: ChildEventRouter,
}

impl<Message> Wrap<Message> {
    pub fn new(style: WrapLayoutStyle) -> Self {
        Self {
            children: Vec::new(),
            style,
            rect: Rect::new_empty(),
            layout_cache: FlexLayoutCache::default(),
            event_router: ChildEventRouter::default(),
        }
    }

    pub fn push<W>(mut self, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        self.children.push(Box::new(child));
        self
    }
}

impl<Message> Widget<Message> for Wrap<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.event_router.dispatch_in(
            &mut self.children,
            self.rect,
            self.layout_cache.child_rects(),
            event,
        )
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        child_dispatch::append_accessibility_children(&self.children, builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        child_dispatch::route_accessibility_action(&mut self.children, path, request)
    }

    fn set_viewport(&mut self, viewport: Rect) {
        child_dispatch::set_viewport_in_children(&mut self.children, viewport);
    }

    fn captures_pointer(&self) -> bool {
        child_dispatch::captures_pointer_in_children(&self.children)
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.event_router.tab_start()
    }

    fn has_focus(&self) -> bool {
        child_dispatch::has_focus_in_children(&self.children)
    }

    fn clear_focus(&mut self) -> bool {
        self.event_router.clear_focus(&mut self.children)
    }

    fn focus_first(&mut self) -> bool {
        self.event_router.focus_first(&mut self.children)
    }

    fn focus_last(&mut self) -> bool {
        self.event_router.focus_last(&mut self.children)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.event_router
            .advance_focus_within(&mut self.children, backwards)
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        child_dispatch::should_dispatch_tab_to_focused_child(&self.children, backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        child_dispatch::frame_request_in_children(&self.children)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let measures = self
            .children
            .iter_mut()
            .map(|child| child.measure(fonts, available_width))
            .collect::<GuiResult<Vec<_>>>()?;
        Ok(measure_wrap(available_width, &measures, self.style))
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            fonts,
            rect,
            FlexKind::Wrap { style: self.style },
        )?;

        for (child, &child_rect) in self.children.iter_mut().zip(child_rects) {
            child.layout(fonts, child_rect)?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        child_dispatch::draw_children_in_clip(
            &mut self.children,
            self.layout_cache.child_rects(),
            canvas,
            fonts,
            caret_visible,
        )
    }

    fn ime_allowed(&self) -> bool {
        child_dispatch::ime_allowed_in_children(&self.children)
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        child_dispatch::ime_cursor_area_in_children(&self.children)
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        child_dispatch::contains_focused_text(&self.children, position)
    }

    fn editing(&self) -> Option<EditingContext> {
        child_dispatch::editing_in_children(&self.children)
    }

    fn focused_rect(&self) -> Option<Rect> {
        child_dispatch::focused_rect_in_children(&self.children)
    }

    fn cursor_icon(&self) -> CursorIcon {
        child_dispatch::cursor_icon_in_children(&self.children)
    }
}
