//! A two-column table ([`Table`]) of label/value rows with alternating row fills, and
//! its [`TableStyle`].
//!
//! Row heights and cell rectangles are computed by [`layout`]; event,
//! focus and accessibility routing is shared with the other containers through
//! [`super::child_dispatch`]. Children are stored flat: even indices are labels, odd
//! indices are values.

pub(crate) mod layout;

#[cfg(test)]
mod tests;

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    appearance::styles::TableStyle,
    graphics::{Canvas, Paint, Point, Rect, drawing::draw_rect_stroke, paint},
    interaction::events::CursorIcon,
    widgets::{
        Event, Measure, TabStart, Update, Widget,
        containers::{
            child_dispatch::{self, ChildEventRouter},
            form_field::FieldNodes,
            form_table::layout::{
                TableLayoutCache, compute_table_layout, measure_table_row_heights,
            },
            layout::geometry::inset_rect,
        },
    },
};
use accesskit::{ActionRequest, Node, NodeId, Role};
use std::ops::Range;

pub struct Table<Message> {
    style: TableStyle,
    children: Vec<Box<dyn Widget<Message>>>,
    group_ends: Vec<usize>,
    layout_only: bool,
    rect: Rect,
    layout_cache: TableLayoutCache,
    event_router: ChildEventRouter,
}

impl<Message> Table<Message> {
    pub fn with_style(style: TableStyle) -> Self {
        Self {
            style,
            children: Vec::new(),
            group_ends: Vec::new(),
            layout_only: false,
            rect: Rect::new_empty(),
            layout_cache: TableLayoutCache::default(),
            event_router: ChildEventRouter::default(),
        }
    }

    /// Use the two columns only for layout, for example when each contains
    /// an independent input. Publish the children in their normal reading order.
    pub fn for_layout_only(mut self) -> Self {
        self.layout_only = true;
        self
    }

    /// Start a separately indexed group of rows in the same grid. This keeps
    /// later groups' accessibility identities stable if an earlier group grows
    /// or disappears. Call at each boundary even when a group has no rows.
    /// All groups share the same column widths, row striping and focus order.
    pub fn start_row_group(mut self) -> Self {
        self.group_ends.push(self.children.len());
        self
    }

    fn group_ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let boundaries = self.group_ends.iter().copied();
        let starts = [0].into_iter().chain(boundaries.clone());
        let ends = boundaries.chain([self.children.len()]);
        starts.zip(ends).map(|(start, end)| start..end)
    }

    pub fn push_row<L, R>(mut self, label: L, value: R) -> Self
    where
        L: Widget<Message> + 'static,
        R: Widget<Message> + 'static,
    {
        self = self.push_row_boxed(Box::new(label), Box::new(value));
        self
    }

    pub fn push_row_boxed(
        mut self,
        label: Box<dyn Widget<Message>>,
        value: Box<dyn Widget<Message>>,
    ) -> Self {
        self.children.push(label);
        self.children.push(value);
        self
    }
}

impl<Message> Widget<Message> for Table<Message> {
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
        if !is_accessible_rect(self.rect) {
            return;
        }
        let mut rows = Vec::new();
        for (group, range) in self.group_ranges().enumerate() {
            if !self.group_ends.is_empty() {
                path.push(group);
            }
            let children = &self.children[range.clone()];
            if self.layout_only {
                child_dispatch::append_accessibility_children(children, builder, path, nodes);
            } else {
                for (local_row, (pair, &row_bounds)) in children
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(self.layout_cache.row_rects().iter().skip(range.start / 2))
                    .enumerate()
                {
                    let index = range.start / 2 + local_row;
                    let FieldNodes {
                        labels,
                        values,
                        caption,
                    } = FieldNodes::collect(pair, local_row * 2, builder, path);
                    if labels.is_empty() && values.is_empty() {
                        continue;
                    }

                    // Keep concrete widgets' existing paths. Structural nodes
                    // have a separate, non-actionable branch per row group so
                    // inserting a site variable cannot retarget a custom row.
                    path.push(usize::MAX);
                    path.push(local_row);
                    let mut cells = Vec::with_capacity(2);
                    for (column, (role, contents)) in
                        [(Role::RowHeader, labels), (Role::Cell, values)]
                            .into_iter()
                            .enumerate()
                    {
                        let mut cell = Node::new(role);
                        cell.set_row_index(index);
                        cell.set_column_index(column);
                        let bounds = self.layout_cache.child_rects()[index * 2 + column];
                        cell.set_bounds(rect_to_accesskit(bounds));
                        if column == 0
                            && let Some(id) = caption
                        {
                            cell.push_labelled_by(id);
                        }
                        path.push(column);
                        cells.push(builder.push_node(path, cell, contents));
                        path.pop();
                    }
                    let mut row = Node::new(Role::Row);
                    row.set_row_index(index);
                    row.set_bounds(rect_to_accesskit(row_bounds));
                    rows.push(builder.push_node(path, row, cells));
                    path.truncate(path.len() - 2);
                }
            }
            if !self.group_ends.is_empty() {
                path.pop();
            }
        }
        if !rows.is_empty() {
            let mut table = Node::new(Role::Table);
            table.set_bounds(rect_to_accesskit(self.rect));
            table.set_column_count(2);
            table.set_row_count(self.children.len() / 2);
            nodes.push(builder.push_node(path, table, rows));
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if self.group_ends.is_empty() {
            return child_dispatch::route_accessibility_action(&mut self.children, path, request);
        }

        let [group, index, rest @ ..] = path else {
            return Update::none();
        };
        let Some(range) = self.group_ranges().nth(*group) else {
            return Update::none();
        };
        if *index >= range.len() {
            return Update::none();
        }

        // Dispatch against the complete table so focus also leaves controls
        // in other groups. A stale index must never spill into the next group.
        child_dispatch::route_accessibility_to_child(
            &mut self.children,
            range.start + index,
            rest,
            request,
        )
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
        let row_heights =
            measure_table_row_heights(&mut self.children, fonts, available_width, &self.style)?;

        Ok(Measure {
            width: available_width.max(0.0),
            height: row_heights.into_iter().sum(),
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let (_, child_rects) = compute_table_layout(
            &mut self.layout_cache,
            &mut self.children,
            fonts,
            rect,
            &self.style,
        )?;

        for (index, &child_rect) in child_rects.iter().enumerate() {
            let padding = if index % 2 == 0 {
                self.style.left_cell_padding
            } else {
                self.style.right_cell_padding
            };

            self.children[index].layout(fonts, inset_rect(child_rect, padding))?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        for (row_index, row_rect) in self.layout_cache.row_rects().iter().enumerate() {
            let mut fill = Paint::default();
            fill.set_anti_alias(true);
            fill.set_color(if row_index % 2 == 0 {
                self.style.odd_fill
            } else {
                self.style.even_fill
            });
            canvas.draw_rect(*row_rect, &fill);
        }

        child_dispatch::draw_children_in_clip(
            &mut self.children,
            self.layout_cache.child_rects(),
            canvas,
            fonts,
            caret_visible,
        )?;

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(paint::Style::Stroke);
        border.set_stroke_width(self.style.border_width);
        border.set_color(self.style.border);
        draw_rect_stroke(canvas, self.rect, self.style.border_width, &border);

        Ok(())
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
