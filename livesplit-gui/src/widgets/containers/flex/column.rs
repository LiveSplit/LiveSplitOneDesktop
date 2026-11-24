//! A vertical flex container that stacks its children top to bottom.
//!
//! Child rectangles come from [`super::flex_layout`]. The container retains
//! measurement and placement; [`super::child_dispatch`] owns common event selection
//! and child queries. Native focus and scheduling belong to the runtime.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{
        Event, Measure, Update, Widget,
        containers::{
            child_dispatch::{self, ChildEventRouter},
            flex::layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
            form_field,
        },
    },
};
use accesskit::{ActionRequest, NodeId};

pub struct Column<Message> {
    // Placement owns the collection; child_dispatch owns its routing/query policy.
    children: Vec<Box<dyn Widget<Message>>>,
    spacing: f32,
    form_field: bool,
    rect: Rect,
    layout_cache: FlexLayoutCache,
    event_router: ChildEventRouter,
}

impl<Message> Default for Column<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> Column<Message> {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            spacing: 0.0,
            form_field: false,
            rect: Rect::new_empty(),
            layout_cache: FlexLayoutCache::default(),
            event_router: ChildEventRouter::default(),
        }
    }

    /// Group this form field for assistive technology. Its first child holds
    /// the visible caption, and subsequent children hold the controls.
    pub fn as_form_field(mut self) -> Self {
        self.form_field = true;
        self
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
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

impl<Message> Widget<Message> for Column<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.event_router
            .dispatch_in(&mut self.children, self.layout_cache.child_rects(), event)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if self.form_field {
            form_field::append_group(&self.children, self.rect, builder, path, nodes);
        } else {
            child_dispatch::append_accessibility_children(&self.children, builder, path, nodes);
        }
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
        let mut height = 0.0;
        let mut max_width: f32 = 0.0;
        let child_count = self.children.len();

        for (index, child) in self.children.iter_mut().enumerate() {
            let measure = child.measure(fonts, available_width)?;
            height += measure.height;

            if index + 1 != child_count {
                height += self.spacing;
            }

            max_width = max_width.max(measure.width);
        }

        Ok(Measure {
            width: max_width,
            height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            fonts,
            rect,
            FlexKind::Column {
                spacing: self.spacing,
            },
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
