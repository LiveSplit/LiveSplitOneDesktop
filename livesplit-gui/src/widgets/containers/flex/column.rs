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
        Event, Measure, SegmentedControl, TabStart, Update, Widget,
        containers::{
            child_dispatch::{self, ChildEventRouter, PressHit},
            flex::layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
            form_field,
        },
    },
};
use accesskit::{ActionRequest, NodeId};

enum Contents {
    Children,
    FormField,
    Tabs,
}

pub struct Column<Message> {
    // Placement owns the collection; child_dispatch owns its routing/query policy.
    children: Vec<Box<dyn Widget<Message>>>,
    spacing: f32,
    contents: Contents,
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
            contents: Contents::Children,
            rect: Rect::new_empty(),
            layout_cache: FlexLayoutCache::default(),
            event_router: ChildEventRouter::default(),
        }
    }

    /// Make this scrollable body the window's default viewport. Fixed siblings
    /// still receive their own keys first. The body must forward scroll events
    /// to its viewport, including when it has no focused child.
    pub fn with_scroll_body(body: impl Widget<Message> + 'static) -> Self {
        let mut column = Self::new().push(body);
        column.event_router.first_child_is_scroll_body = true;
        column
    }

    /// Uniform editable rows already resolve the pressed row to preserve pointer
    /// capture. Keep that targeted delivery and record its place in column order.
    pub(crate) fn press_child(&mut self, hit: Option<usize>, event: Event<'_>) -> Update<Message> {
        self.event_router
            .primary_press(&mut self.children, hit.map(PressHit::Child), |children| {
                hit.and_then(|index| children.get_mut(index))
                    .map_or_else(Update::none, |child| child.handle_event(event))
            })
    }

    /// Group this form field for assistive technology. Its first child holds
    /// the visible caption, and subsequent children hold the controls.
    pub fn as_form_field(mut self) -> Self {
        self.contents = Contents::FormField;
        self
    }

    /// Stack a tab strip above the panel supplied by its owner. The owner
    /// swaps the panel contents when selection changes. The two widgets keep
    /// ordinary column layout, keyboard order and action paths.
    pub fn tabbed(
        tabs: SegmentedControl,
        panel: impl Widget<Message> + 'static,
    ) -> impl Widget<Message> {
        let mut column = Self::new().push(tabs).push(panel);
        column.contents = Contents::Tabs;
        column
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
        match self.contents {
            Contents::Children => {
                child_dispatch::append_accessibility_children(&self.children, builder, path, nodes)
            }
            Contents::FormField => {
                form_field::append_group(&self.children, self.rect, builder, path, nodes)
            }
            Contents::Tabs => {
                // A tabbed column has exactly these two children and layout
                // supplies the panel's own bounds, excluding the tab strip.
                let [_, bounds] = self.layout_cache.child_rects() else {
                    return;
                };
                builder.append_tab_panel(
                    path,
                    nodes,
                    *bounds,
                    |builder, path, roots| {
                        path.push(0);
                        self.children[0].append_accessibility(builder, path, roots);
                        path.pop();
                    },
                    |builder, path, roots| {
                        path.push(1);
                        self.children[1].append_accessibility(builder, path, roots);
                        path.pop();
                    },
                );
            }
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
