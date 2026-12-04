//! Selectable-list items, interaction, reordering, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.
//! Reorderable trees use preorder rows, with descendants immediately following
//! their parent at greater indentation. A placeholder is an insertion slot in
//! an empty container. The caller owns the actual move.

pub use crate::appearance::styles::{SelectableListColors, SelectableListStyle};
use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{
        Canvas, Color, Paint, Point, Rect,
        drawing::{draw_control_outline, draw_rect_stroke, draw_vertical_gradient_rect},
        paint,
        text::FontStyle,
    },
    interaction::{
        events::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
        list_navigation::{RowBoundary, RowDirection, adjacent_row},
    },
    widgets::{
        Event, Measure, Update, Widget,
        content::typography::{build_paragraph, measure_text},
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role};
use std::{borrow::Cow, cell::RefCell, rc::Rc};

const DRAG_START_DISTANCE_SQUARED: f32 = 16.0;

fn reorder_marker_color() -> Color {
    Color::from_rgb(50, 114, 241)
}

#[derive(Clone, Copy)]
enum ReorderIndicator {
    Before(usize),
    After(usize),
    FillPlaceholder(usize),
}

/// The callback addresses a row in the flattened list. Its marker may lie
/// beyond other rows when the destination has a visible subtree.
#[derive(Clone, Copy)]
struct ReorderTarget {
    row: usize,
    indicator: ReorderIndicator,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SelectableListItem {
    pub label: String,
    pub indent_level: usize,
    pub is_placeholder: bool,
}

impl SelectableListItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            indent_level: 0,
            is_placeholder: false,
        }
    }

    pub fn with_indent(mut self, indent_level: usize) -> Self {
        self.indent_level = indent_level;
        self
    }

    pub fn placeholder(mut self, is_placeholder: bool) -> Self {
        self.is_placeholder = is_placeholder;
        self
    }
}

// Reordering starts only after physical motion crosses the drag threshold.
// Both phases retain the pressed row while the pointer moves across the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Idle,
    Pressed { row: usize, start: Point },
    Dragging { row: usize },
}

#[derive(Clone)]
struct SelectableListState {
    items: Vec<SelectableListItem>,
    selected: Option<usize>,
    drag: Drag,
}

pub struct SelectableListHandle(Rc<RefCell<SelectableListState>>);

impl Clone for SelectableListHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl SelectableListHandle {
    pub fn new<I>(items: I, selected: Option<usize>) -> Self
    where
        I: IntoIterator<Item = SelectableListItem>,
    {
        let items = items.into_iter().collect::<Vec<_>>();
        let selected = selected.filter(|&index| index < items.len());
        Self(Rc::new(RefCell::new(SelectableListState {
            items,
            selected,
            drag: Drag::Idle,
        })))
    }

    pub fn items(&self) -> Vec<SelectableListItem> {
        self.0.borrow().items.clone()
    }

    pub fn selected(&self) -> Option<usize> {
        self.0.borrow().selected
    }

    pub fn set_selected(&self, selected: Option<usize>) -> bool {
        let mut state = self.0.borrow_mut();
        let selected = selected.filter(|&index| index < state.items.len());

        if state.selected == selected {
            return false;
        }

        state.drag = Drag::Idle;
        state.selected = selected;
        true
    }

    pub fn set_items_and_selected<I>(&self, items: I, selected: Option<usize>) -> bool
    where
        I: IntoIterator<Item = SelectableListItem>,
    {
        let mut state = self.0.borrow_mut();
        let items = items.into_iter().collect::<Vec<_>>();
        let selected = selected.filter(|&index| index < items.len());

        if state.items == items && state.selected == selected {
            return false;
        }

        // A drag refers to the selected row in the list that was pressed.
        // Rebuilding with an identical snapshot can keep it. Changed content
        // can put a different component at the same index, even at equal length.
        state.drag = Drag::Idle;
        state.items = items;
        state.selected = selected;
        true
    }

    fn drag_state(&self) -> Drag {
        self.0.borrow().drag
    }

    fn set_drag(&self, drag: Drag) {
        self.0.borrow_mut().drag = drag;
    }
}

pub struct SelectableList<Message = ()> {
    handle: SelectableListHandle,
    accessibility_label: Option<Cow<'static, str>>,
    style: SelectableListStyle,
    rect: Rect,
    cursor_position: Point,
    hovered_index: Option<usize>,
    focused: bool,
    focus_visible: bool,
    on_drop: Option<Box<dyn Fn(usize) -> Message>>,
}

impl<Message> SelectableList<Message> {
    /// Captures the supplied style; the caller chooses its appearance.
    /// Construction neither observes nor resets the shared selection/drag model;
    /// reorder callbacks remain caller-supplied through `with_reorder_message`.
    pub fn new_with_style(handle: SelectableListHandle, style: SelectableListStyle) -> Self {
        Self {
            handle,
            accessibility_label: None,
            style,
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            hovered_index: None,
            focused: false,
            focus_visible: false,
            on_drop: None,
        }
    }

    /// Name the list independently of the currently selected option.
    pub fn with_accessibility_label(mut self, label: impl Into<Cow<'static, str>>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn with_style(mut self, style: SelectableListStyle) -> Self {
        self.style = style;
        self
    }

    /// On drop, pass the destination row under the pointer. Moving down places
    /// the selection after that row's subtree, moving up places it before the
    /// row, and dropping on a placeholder fills it.
    pub fn with_reorder_message(mut self, on_drop: impl Fn(usize) -> Message + 'static) -> Self {
        self.on_drop = Some(Box::new(on_drop));
        self
    }

    fn row_rect(&self, index: usize) -> Rect {
        Rect::from_xywh(
            self.rect.left,
            self.rect.top + self.style.row_height * index as f32,
            self.rect.width(),
            self.style.row_height,
        )
    }

    fn hit_index(&self, point: Point) -> Option<usize> {
        (0..self.handle.0.borrow().items.len()).find(|&index| {
            let rect = self.row_rect(index);
            rect.contains_point_inclusive(point)
        })
    }

    fn update_hover(&mut self, position: Point) -> bool {
        self.cursor_position = position;
        let hovered = self.hit_index(position);
        let changed = hovered != self.hovered_index;
        self.hovered_index = hovered;
        changed
    }

    fn handle_cursor_moved(&mut self, position: Point) -> Update<Message> {
        let mut changed = self.update_hover(position);
        if let Drag::Pressed { row, start } = self.handle.drag_state() {
            let delta_x = position.x - start.x;
            let delta_y = position.y - start.y;
            if delta_x * delta_x + delta_y * delta_y >= DRAG_START_DISTANCE_SQUARED {
                self.handle.set_drag(Drag::Dragging { row });
                changed = true;
            }
        }
        Update::redraw_if(changed)
    }

    fn handle_primary_button(
        &mut self,
        state: ElementState,
        position: Option<Point>,
    ) -> Update<Message> {
        // A press or release can arrive without a preceding move at that
        // position. Use its coordinates before choosing either end of a drag.
        let hover_changed = position.is_some_and(|point| self.update_hover(point));
        match state {
            ElementState::Pressed => {
                let focused = self.hovered_index.is_some();
                let changed_focus = self.focused != focused || self.focus_visible;
                self.focused = focused;
                self.focus_visible = false;

                let changed = self
                    .hovered_index
                    .is_some_and(|index| self.handle.set_selected(Some(index)));
                let mut model = self.handle.0.borrow_mut();
                model.drag = match self.hovered_index {
                    Some(row)
                        if self.on_drop.is_some()
                            && model
                                .items
                                .get(row)
                                .is_some_and(|item| !item.is_placeholder) =>
                    {
                        Drag::Pressed {
                            row,
                            start: self.cursor_position,
                        }
                    }
                    _ => Drag::Idle,
                };

                Update::redraw_if(changed || changed_focus || hover_changed)
            }
            ElementState::Released => {
                let pointer_down = self.handle.drag_state() != Drag::Idle;
                let target = self.reorder_target();
                self.handle.set_drag(Drag::Idle);
                if let (Some(target), Some(on_drop)) = (target, &self.on_drop) {
                    return Update::redraw_with(on_drop(target.row));
                }
                Update::redraw_if(pointer_down || hover_changed)
            }
        }
    }

    fn reorder_target(&self) -> Option<ReorderTarget> {
        self.on_drop.as_ref()?;
        let state = self.handle.0.borrow();
        let Drag::Dragging { row: source } = state.drag else {
            return None;
        };
        let target = self.hovered_index?;
        let origin = state.items.get(source)?;
        let destination = state.items.get(target)?;
        if state.selected != Some(source) || source == target || origin.is_placeholder {
            return None;
        }

        // A group's descendants move with it. Advertising a drop there would
        // draw an insertion marker and submit a change the editor cannot make.
        if source < target
            && state.items[source + 1..=target]
                .iter()
                .all(|row| row.indent_level > origin.indent_level)
        {
            return None;
        }

        let indicator = if destination.is_placeholder {
            ReorderIndicator::FillPlaceholder(target)
        } else if source < target {
            let descendants = state.items[target + 1..]
                .iter()
                .take_while(|row| row.indent_level > destination.indent_level)
                .count();
            ReorderIndicator::After(target + descendants)
        } else {
            ReorderIndicator::Before(target)
        };
        Some(ReorderTarget {
            row: target,
            indicator,
        })
    }

    fn reorder_indicator_rect(&self, target: ReorderTarget) -> Rect {
        let mut rect = match target.indicator {
            ReorderIndicator::Before(target) => {
                let boundary_y = self.row_rect(target).top;
                let top = if target == 0 {
                    boundary_y
                } else {
                    boundary_y - 1.0
                };

                Rect::from_xywh(self.rect.left, top, self.rect.width(), 2.0)
            }
            ReorderIndicator::After(target) => {
                let boundary_y = self.row_rect(target).bottom;
                Rect::from_xywh(self.rect.left, boundary_y - 1.0, self.rect.width(), 2.0)
            }
            ReorderIndicator::FillPlaceholder(target) => self.row_rect(target),
        };
        // Dropping after a group and after its last child can share the same
        // horizontal boundary. Indent the marker to show which sibling level
        // will receive the moved row.
        let depth = self.handle.0.borrow().items[target.row].indent_level;
        rect.left = (rect.left + depth as f32 * self.style.indent_width).min(rect.right);
        rect
    }
}

impl<Message> Widget<Message> for SelectableList<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match event {
            // Activation must not grant keyboard focus to an untouched control.
            Event::WindowFocused(true) => Update::none(),
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                let changed = self.focused != focused || (!focused && self.focus_visible);
                self.focused = focused;

                if !focused {
                    self.focus_visible = false;
                    self.handle.set_drag(Drag::Idle);
                }

                Update::redraw_if(changed)
            }
            Event::PointerPosition { position } => Update::redraw_if(self.update_hover(position)),
            Event::CursorMoved { position, .. } => self.handle_cursor_moved(position),
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered_index.take().is_some();
                Update::redraw_if(changed)
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
                position,
                ..
            } => self.handle_primary_button(state, position),
            Event::MouseInput {
                state: ElementState::Released,
                ..
            } => {
                let changed = self.handle.drag_state() != Drag::Idle;
                self.handle.set_drag(Drag::Idle);
                Update::redraw_if(changed)
            }

            Event::KeyboardInput(event) if self.focused && event.state == ElementState::Pressed => {
                let direction = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowUp) => RowDirection::Previous,
                    Key::Named(NamedKey::ArrowDown) => RowDirection::Next,
                    _ => return Update::none(),
                };

                let next = {
                    let state = self.handle.0.borrow();
                    // Lists step from row zero when selection is absent. Keep
                    // this distinct from a closed dropdown's edge-entry policy.
                    adjacent_row(
                        Some(state.selected.unwrap_or(0)),
                        state.items.len(),
                        direction,
                        RowBoundary::Clamp,
                    )
                };

                Update::redraw_if(self.handle.set_selected(next)).handled_key()
            }
            _ => Update::none(),
        }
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

        let state = self.handle.0.borrow();
        let mut group = Node::new(Role::ListBox);
        if let Some(label) = &self.accessibility_label {
            group.set_label(label.as_ref());
        }
        group.set_bounds(rect_to_accesskit(self.rect));
        nodes.push(
            builder.push_choices(
                path,
                group,
                Role::ListBoxOption,
                state
                    .items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| (item.label.as_str(), self.row_rect(index))),
                state.selected,
                self.focused,
            ),
        );
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if path.is_empty() && request.action == Action::Focus {
            return Update::redraw_if(self.focus_first());
        }

        let &[index] = path else {
            return Update::none();
        };
        if index >= self.handle.0.borrow().items.len() {
            return Update::none();
        }

        match request.action {
            Action::Focus | Action::Click => {
                let selected = self.handle.set_selected(Some(index));
                let focused = self.focus_first();
                Update::redraw_if(selected || focused)
            }
            _ => Update::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    fn focus_first(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;

        if self.handle.selected().is_none() {
            // The enclosing focus acquisition already invalidates the list selection.
            let _ = self.handle.set_selected(Some(0));
        }

        changed
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let state = self.handle.0.borrow();
        let max_width = state
            .items
            .iter()
            .map(|item| {
                measure_text(
                    fonts,
                    &item.label,
                    self.style.font_size,
                    self.style.font_families,
                    100_000.0,
                    placeholder_style(item.is_placeholder),
                )
                .width
                    + self.style.padding_x * 2.0
                    + item.indent_level as f32 * self.style.indent_width
            })
            .fold(0.0, f32::max);

        Ok(Measure {
            width: max_width.min(available_width.max(0.0)),
            height: state.items.len() as f32 * self.style.row_height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        let state = self.handle.0.borrow();

        if state.items.is_empty() {
            return Ok(());
        }

        let mut shadow = Paint::default();
        shadow.set_anti_alias(true);
        shadow.set_color(self.style.colors.shadow);

        canvas.draw_rect(
            Rect::from_xywh(
                self.rect.left,
                self.rect.top + 2.0,
                self.rect.width(),
                self.rect.height(),
            ),
            &shadow,
        );

        let selected = state.selected;
        let display_hovered_index = if matches!(state.drag, Drag::Dragging { .. }) {
            None
        } else {
            self.hovered_index
        };

        for (index, item) in state.items.iter().enumerate() {
            let row_rect = self.row_rect(index);

            if selected == Some(index) {
                let (top, bottom) = if display_hovered_index == Some(index) {
                    (
                        self.style.colors.selected_hover_fill_top,
                        self.style.colors.selected_hover_fill_bottom,
                    )
                } else {
                    (
                        self.style.colors.selected_fill_top,
                        self.style.colors.selected_fill_bottom,
                    )
                };

                draw_vertical_gradient_rect(canvas, row_rect, top, bottom);
            } else {
                let mut fill = Paint::default();
                fill.set_anti_alias(true);
                fill.set_color(if display_hovered_index == Some(index) {
                    self.style.colors.hover_fill
                } else if index % 2 == 0 {
                    self.style.colors.even_fill
                } else {
                    self.style.colors.odd_fill
                });
                canvas.draw_rect(row_rect, &fill);
            }

            let paragraph = build_paragraph(
                fonts,
                &item.label,
                self.style.font_size,
                self.style.font_families,
                if selected == Some(index) {
                    self.style.colors.selected_text
                } else if let Some(color) = self
                    .style
                    .colors
                    .hover_text
                    .filter(|_| display_hovered_index == Some(index))
                {
                    color
                } else if item.is_placeholder {
                    self.style.colors.placeholder_text
                } else {
                    self.style.colors.text
                },
                (row_rect.width()
                    - self.style.padding_x * 2.0
                    - item.indent_level as f32 * self.style.indent_width)
                    .max(1.0),
                placeholder_style(item.is_placeholder),
            );

            paragraph.paint(
                canvas,
                Point::new(
                    row_rect.left
                        + self.style.padding_x
                        + item.indent_level as f32 * self.style.indent_width,
                    row_rect.top + ((row_rect.height() - paragraph.height()) * 0.5).max(0.0),
                ),
            );
        }

        if let Some(target) = self.reorder_target() {
            let mut marker = Paint::default();
            marker.set_anti_alias(true);
            marker.set_color(reorder_marker_color());

            let indicator_rect = self.reorder_indicator_rect(target);

            match target.indicator {
                ReorderIndicator::FillPlaceholder(_) => {
                    marker.set_style(paint::Style::Stroke);
                    marker.set_stroke_width(2.0);
                    draw_rect_stroke(canvas, indicator_rect, 2.0, &marker);
                }
                ReorderIndicator::Before(_) | ReorderIndicator::After(_) => {
                    canvas.draw_rect(indicator_rect, &marker);
                }
            }
        }

        draw_control_outline(
            canvas,
            self.rect,
            // The list frame stays square, independently of the rounded
            // controls around it and the row-selection/reorder decorations.
            0.0,
            if self.focus_visible {
                self.style.focused_border_width
            } else {
                self.style.border_width
            },
            if self.focus_visible {
                self.style.colors.focused_border
            } else {
                self.style.colors.border
            },
        );

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        if !self.focused {
            return None;
        }

        self.handle.selected().map(|index| self.row_rect(index))
    }

    fn cursor_icon(&self) -> CursorIcon {
        if matches!(self.handle.drag_state(), Drag::Dragging { .. }) {
            CursorIcon::Grabbing
        } else if self.hovered_index.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod pointer_tests {
    use crate::{
        appearance::theme::Appearance, graphics::text::FontMgr,
        widgets::controls::selectable_list::*,
    };

    #[test]
    fn layout_refresh_does_not_start_a_drag() {
        let handle = SelectableListHandle::new([SelectableListItem::new("Test")], Some(0));

        let mut list = SelectableList::<()>::new_with_style(
            handle.clone(),
            Appearance::Dark.selectable_list_style(),
        );

        list.layout(
            &FontContext::new(FontMgr::new()),
            Rect::from_xywh(0.0, 0.0, 200.0, 100.0),
        )
        .unwrap();
        let pressed = Drag::Pressed {
            row: 0,
            start: Point::new(5.0, 5.0),
        };
        handle.set_drag(pressed);
        let update = list.handle_event(Event::PointerPosition {
            position: Point::new(150.0, 15.0),
        });
        assert!(update.message.is_none());
        assert_eq!(
            handle.drag_state(),
            pressed,
            "only physical motion can start a drag"
        );

        assert_eq!(list.hovered_index, Some(0));
    }
}

#[cfg(test)]
mod drawing_tests {
    //! Golden-pixel check for this control's gradient painting.
    use crate::{graphics::drawing::tests, widgets::controls::selectable_list};
    use std::io;

    #[test]
    fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
        tests::assert_gradient_pixels(
            |canvas, rect, top, bottom, _| {
                selectable_list::draw_vertical_gradient_rect(canvas, rect, top, bottom);
            },
            true,
        )
    }
}

/// Placeholder rows are set in italics so that they read as a hint rather
/// than as one of the values.
fn placeholder_style(is_placeholder: bool) -> FontStyle {
    FontStyle::from_emphasis(false, is_placeholder)
}
