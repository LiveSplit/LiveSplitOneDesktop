//! A horizontal flex container that lays its children out left to right.
//!
//! Child rectangles come from [`super::flex_layout`]. The container retains
//! measurement and placement; [`super::child_dispatch`] owns common event selection
//! and child queries. Native focus and scheduling belong to the runtime.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    widgets::{
        Event, Measure, Update, Widget,
        containers::{
            align::VerticalAlign,
            child_dispatch::{self, ChildEventRouter},
            flex_layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
        },
    },
};
use accesskit::{ActionRequest, NodeId};
use skia_safe::{Canvas, Rect};
use winit::cursor::CursorIcon;

pub struct Row<Message> {
    children: Vec<Box<dyn Widget<Message>>>,
    spacing: f32,
    vertical_align: VerticalAlign,
    rect: Rect,
    layout_cache: FlexLayoutCache,
    event_router: ChildEventRouter,
}

impl<Message> Default for Row<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> Row<Message> {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            spacing: 0.0,
            vertical_align: VerticalAlign::Center,
            rect: Rect::new_empty(),
            layout_cache: FlexLayoutCache::default(),
            event_router: ChildEventRouter::default(),
        }
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn vertical_align(mut self, vertical_align: VerticalAlign) -> Self {
        self.vertical_align = vertical_align;
        self
    }

    pub fn push<W>(mut self, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        self.children.push(Box::new(child));
        self
    }
}

impl<Message> Widget<Message> for Row<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.event_router.dispatch(&mut self.children, event)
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

    fn has_focus(&self) -> bool {
        child_dispatch::has_focus_in_children(&self.children)
    }

    fn clear_focus(&mut self) -> bool {
        child_dispatch::clear_focus_in_children(&mut self.children)
    }

    fn focus_first(&mut self) -> bool {
        child_dispatch::focus_first_in_children(&mut self.children)
    }

    fn focus_last(&mut self) -> bool {
        child_dispatch::focus_last_in_children(&mut self.children)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        child_dispatch::advance_focus_in_children(&mut self.children, backwards)
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        child_dispatch::should_dispatch_tab_to_focused_child(&self.children, backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        child_dispatch::frame_request_in_children(&self.children)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let available_width = available_width.max(0.0);
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            fonts,
            Rect::from_xywh(0.0, 0.0, available_width, 10_000.0),
            FlexKind::Row {
                spacing: self.spacing,
                // Measurement asks for natural height. Stretching against the
                // probe's finite height would turn every row into a 10,000px
                // row; only layout may stretch children to the assigned height.
                vertical_align: if matches!(self.vertical_align, VerticalAlign::Stretch) {
                    VerticalAlign::Start
                } else {
                    self.vertical_align
                },
            },
        )?;

        let width = child_rects
            .iter()
            .fold(0.0_f32, |max_width, rect| max_width.max(rect.right));
        let max_height = child_rects
            .iter()
            .fold(0.0_f32, |max_height, rect| max_height.max(rect.height()));

        Ok(Measure {
            width: width.min(available_width),
            height: max_height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            fonts,
            rect,
            FlexKind::Row {
                spacing: self.spacing,
                vertical_align: self.vertical_align,
            },
        )?;

        for (child, &child_rect) in self.children.iter_mut().zip(child_rects) {
            child.layout(fonts, child_rect)?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        for child in &mut self.children {
            child.draw(canvas, fonts, caret_visible)?;
        }

        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        child_dispatch::ime_allowed_in_children(&self.children)
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        child_dispatch::ime_cursor_area_in_children(&self.children)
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
