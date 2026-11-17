//! Selectable-list items, interaction, reordering, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::{SelectableListColors, SelectableListStyle};
use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::{draw_control_outline, draw_rect_stroke, draw_vertical_gradient_rect},
    graphics::{Canvas, Color, Paint, Point, Rect, paint},
    input::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    list_navigation::{RowBoundary, RowDirection, adjacent_row},
    widgets::{
        Event, Measure, Update, Widget,
        text::{build_paragraph, measure_text},
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role};
use std::{cell::RefCell, rc::Rc};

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

#[derive(Clone)]
struct SelectableListState {
    items: Vec<SelectableListItem>,
    selected: Option<usize>,
    pointer_down: bool,
    pressed_index: Option<usize>,
    drag_start_position: Option<Point>,
    drag_origin: Option<usize>,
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
            pointer_down: false,
            pressed_index: None,
            drag_start_position: None,
            drag_origin: None,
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

        state.items = items;
        state.selected = selected;

        if state
            .pressed_index
            .is_some_and(|index| index >= state.items.len())
            || state
                .drag_origin
                .is_some_and(|index| index >= state.items.len())
        {
            state.pointer_down = false;
            state.pressed_index = None;
            state.drag_start_position = None;
            state.drag_origin = None;
        }

        true
    }

    fn drag_state(&self) -> (bool, Option<usize>, Option<Point>, Option<usize>) {
        let state = self.0.borrow();
        (
            state.pointer_down,
            state.pressed_index,
            state.drag_start_position,
            state.drag_origin,
        )
    }

    fn begin_press(&self, pressed_index: usize, cursor_position: Point) {
        let mut state = self.0.borrow_mut();
        state.pointer_down = true;
        state.pressed_index = Some(pressed_index);
        state.drag_start_position = Some(cursor_position);
        state.drag_origin = None;
    }

    fn set_drag_origin(&self, drag_origin: Option<usize>) {
        self.0.borrow_mut().drag_origin = drag_origin;
    }

    fn clear_interaction_state(&self) {
        let mut state = self.0.borrow_mut();
        state.pointer_down = false;
        state.pressed_index = None;
        state.drag_start_position = None;
        state.drag_origin = None;
    }
}

pub struct SelectableList<Message = ()> {
    handle: SelectableListHandle,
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
            style,
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            hovered_index: None,
            focused: false,
            focus_visible: false,
            on_drop: None,
        }
    }

    pub fn with_style(mut self, style: SelectableListStyle) -> Self {
        self.style = style;
        self
    }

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
        let items = self.handle.items();
        items.iter().enumerate().find_map(|(index, _)| {
            let rect = self.row_rect(index);
            (point.x >= rect.left
                && point.x <= rect.right
                && point.y >= rect.top
                && point.y <= rect.bottom)
                .then_some(index)
        })
    }

    fn reorder_indicator(&self) -> Option<ReorderIndicator> {
        let (_, _, _, drag_origin) = self.handle.drag_state();
        let items = self.handle.items();

        match (drag_origin, self.hovered_index, self.on_drop.as_ref()) {
            (Some(source), Some(target), Some(_)) if source != target => {
                items.get(target).map(|item| {
                    if item.is_placeholder {
                        ReorderIndicator::FillPlaceholder(target)
                    } else if source < target {
                        ReorderIndicator::After(self.last_descendant_index(&items, target))
                    } else {
                        ReorderIndicator::Before(target)
                    }
                })
            }
            _ => None,
        }
    }

    fn last_descendant_index(&self, items: &[SelectableListItem], target: usize) -> usize {
        let Some(item) = items.get(target) else {
            return target;
        };

        let parent_indent = item.indent_level;
        let mut last_descendant = target;

        for (index, next_item) in items.iter().enumerate().skip(target + 1) {
            if next_item.indent_level <= parent_indent {
                break;
            }

            last_descendant = index;
        }

        last_descendant
    }

    fn reorder_drop_target(&self) -> Option<usize> {
        self.reorder_indicator().map(|indicator| match indicator {
            ReorderIndicator::Before(target)
            | ReorderIndicator::After(target)
            | ReorderIndicator::FillPlaceholder(target) => target,
        })
    }

    fn reorder_indicator_rect(&self, indicator: ReorderIndicator) -> Rect {
        match indicator {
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
        }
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
                    self.handle.clear_interaction_state();
                }

                Update::redraw_if(changed)
            }
            Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered = self.hit_index(position);
                let changed = hovered != self.hovered_index;
                self.hovered_index = hovered;
                Update::redraw_if(changed)
            }
            Event::CursorMoved { position, .. } => {
                self.cursor_position = position;
                let hovered = self.hit_index(position);
                let mut changed = hovered != self.hovered_index;
                self.hovered_index = hovered;

                let (pointer_down, pressed_index, drag_start_position, drag_origin) =
                    self.handle.drag_state();

                if pointer_down
                    && drag_origin.is_none()
                    && let (Some(pressed_index), Some(start)) = (pressed_index, drag_start_position)
                {
                    let delta_x = position.x - start.x;
                    let delta_y = position.y - start.y;

                    if delta_x * delta_x + delta_y * delta_y >= DRAG_START_DISTANCE_SQUARED {
                        self.handle.set_drag_origin(Some(pressed_index));
                        changed = true;
                    }
                }

                Update::redraw_if(changed)
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered_index.take().is_some();
                Update::redraw_if(changed)
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    let focused = self.hovered_index.is_some();
                    let changed_focus = self.focused != focused || self.focus_visible;
                    self.focused = focused;
                    self.focus_visible = false;

                    if let Some(index) = self.hovered_index {
                        self.handle.begin_press(index, self.cursor_position);
                    } else {
                        self.handle.clear_interaction_state();
                    }

                    let changed = self
                        .hovered_index
                        .is_some_and(|index| self.handle.set_selected(Some(index)));
                    Update::redraw_if(changed || changed_focus)
                }
                ElementState::Released => {
                    let (pointer_down, _, _, drag_origin) = self.handle.drag_state();
                    let reorder_target = self.reorder_drop_target();
                    self.handle.clear_interaction_state();

                    if let (Some(_source), Some(target), Some(on_drop)) =
                        (drag_origin, reorder_target, self.on_drop.as_ref())
                    {
                        return Update::redraw_with(on_drop(target));
                    }

                    Update::redraw_if(pointer_down || drag_origin.is_some())
                }
            },
            Event::MouseInput {
                state: ElementState::Released,
                ..
            } => {
                let (pointer_down, _, _, drag_origin) = self.handle.drag_state();
                let changed = pointer_down || drag_origin.is_some();
                self.handle.clear_interaction_state();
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

                Update::redraw_if(self.handle.set_selected(next))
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
        let items = self.handle.items();
        let max_width = items
            .iter()
            .map(|item| {
                measure_text(
                    fonts,
                    &item.label,
                    self.style.font_size,
                    self.style.font_families,
                    100_000.0,
                    item.is_placeholder,
                    false,
                )
                .width
                    + self.style.padding_x * 2.0
                    + item.indent_level as f32 * self.style.indent_width
            })
            .fold(0.0, f32::max);

        Ok(Measure {
            width: max_width.min(available_width.max(0.0)),
            height: items.len() as f32 * self.style.row_height,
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
        let items = self.handle.items();

        if items.is_empty() {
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

        let selected = self.handle.selected();
        let drag_origin = self.handle.drag_state().3;
        let display_hovered_index = if drag_origin.is_some() {
            None
        } else {
            self.hovered_index
        };

        for (index, item) in items.iter().enumerate() {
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
                item.is_placeholder,
                false,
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

        if let Some(indicator) = self.reorder_indicator() {
            let mut marker = Paint::default();
            marker.set_anti_alias(true);
            marker.set_color(reorder_marker_color());

            let indicator_rect = self.reorder_indicator_rect(indicator);

            match indicator {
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
        if self.handle.drag_state().3.is_some() {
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
    use crate::{graphics::text::FontMgr, theme::Appearance, widgets::selectable_list::*};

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
        handle.begin_press(0, Point::new(5.0, 5.0));
        let update = list.handle_event(Event::PointerPosition {
            position: Point::new(150.0, 15.0),
        });
        assert!(update.message.is_none());
        let (down, _, _, drag_origin) = handle.drag_state();

        assert!(
            down,
            "a layout refresh must not release a held mouse button"
        );

        assert!(
            drag_origin.is_none(),
            "only physical motion can cross the drag threshold"
        );

        assert_eq!(list.hovered_index, Some(0));
    }
}

#[cfg(test)]
mod drawing_tests {
    //! Golden-pixel check for this control's gradient painting.
    use crate::{drawing::tests, widgets::selectable_list};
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
