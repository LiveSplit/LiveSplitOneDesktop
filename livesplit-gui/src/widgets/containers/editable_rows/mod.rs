//! Uniform-row pointer capture, cell navigation and widget forwarding.
//!
//! Callers assemble row widgets and focusable cells on the UI thread. Domain
//! selection/hover policy is injected separately and runs after cell borrows end;
//! this module owns neither row data, painting nor scrolling. Each row has at
//! least one focusable cell, and the supplied positive row height matches layout.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Point, Rect},
    interaction::events::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    text::editor::{EditCommand, Movement},
    widgets::{Column, Event, Measure, Slot, SlotHandle, TabStart, Update, Widget},
};

#[cfg(test)]
mod tests;

/// Row-position notifications; the embedding view maps positions to domain keys.
/// Implementations must not replace table content reentrantly from these calls.
pub trait TableBodyInteraction<Message> {
    /// Publish the pointer's row, or `None` outside the body. Positions are valid
    /// for the supplied row list; repeated observations need not indicate a change.
    /// Observe the hovered row when the caller has hover-dependent controls.
    fn hovered_row_changed(&self, _row: Option<usize>) {}

    /// Synchronize selection when traversal or an accessibility action enters a row.
    /// Cell borrows have ended before this notification runs.
    fn row_focused(&self, row: usize);

    /// Produce the selection action after an arrow key successfully moves focus.
    /// Returning a message lets the caller apply domain edits after dispatch.
    fn select_row(&self, row: usize) -> Message;
}

/// A retained row and its nonempty list of keyboard-addressable cells.
pub struct EditableTableRow<Message> {
    widget: SlotHandle<Message>,
    cells: Vec<SlotHandle<Message>>,
}

impl<Message> EditableTableRow<Message> {
    /// Retain a row and its cells in keyboard order, rejecting an empty cell list.
    ///
    /// Cells must belong to `widget` and support focus. Keeping their shared slots
    /// permits vertical navigation without inspecting the row's private layout.
    pub fn new(widget: SlotHandle<Message>, cells: Vec<SlotHandle<Message>>) -> Option<Self> {
        (!cells.is_empty()).then_some(Self { widget, cells })
    }
}

/// A uniform-height row stack with pointer capture and vertical cell navigation.
/// Painting, domain selection and scroll-into-view policy belong to its callers.
pub struct EditableTableBody<Message, I> {
    root: Column<Message>,
    interaction: I,
    row_handles: Vec<SlotHandle<Message>>,
    cell_handles: Vec<Vec<SlotHandle<Message>>>,
    row_height: f32,
    rect: Rect,
    cursor_position: Point,
    pressed_row: Option<usize>,
}

impl<Message: 'static, I: TableBodyInteraction<Message>> EditableTableBody<Message, I> {
    /// Mount rows in order; an empty iterator creates an inert, empty body.
    ///
    /// `row_height` must be finite, positive and equal each row's laid-out height.
    /// The body and shared row/cell slots stay on their originating UI thread;
    /// interaction callbacks must not reenter or replace these mounted widgets.
    /// Storage is allocated at construction, then borrowed during input and draw.
    pub fn new(
        row_height: f32,
        rows: impl IntoIterator<Item = EditableTableRow<Message>>,
        interaction: I,
    ) -> Self {
        let rows = rows.into_iter();
        let count = rows.size_hint().0;
        let mut root = Column::new().spacing(0.0);
        let mut row_handles = Vec::with_capacity(count);
        let mut cell_handles = Vec::with_capacity(count);

        for row in rows {
            root = root.push(Slot::new(row.widget.clone()));
            row_handles.push(row.widget);
            cell_handles.push(row.cells);
        }

        Self {
            root,
            interaction,
            row_handles,
            cell_handles,
            row_height,
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            pressed_row: None,
        }
    }

    fn row_at_position(&self, position: Point) -> Option<usize> {
        if position.x < self.rect.left
            || position.x >= self.rect.right
            || position.y < self.rect.top
            || position.y >= self.rect.bottom
        {
            return None;
        }

        let row = ((position.y - self.rect.top) / self.row_height).floor() as usize;
        (row < self.row_handles.len()).then_some(row)
    }

    fn clear_pointer_state_except(&self, target_row: Option<usize>) -> Update<Message> {
        let mut update = Update::none();

        for (row_index, row_handle) in self.row_handles.iter().enumerate() {
            if Some(row_index) == target_row {
                continue;
            }

            let row_update = row_handle.handle_event(Event::CursorLeft);
            update.needs_redraw |= row_update.needs_redraw;

            if update.message.is_none() {
                update.message = row_update.message;
            }
        }

        update
    }

    fn focused_cell(&self) -> Option<(usize, usize)> {
        self.cell_handles
            .iter()
            .enumerate()
            .find_map(|(row_index, row)| {
                row.iter()
                    .position(SlotHandle::has_focus)
                    .map(|column_index| (row_index, column_index))
            })
    }

    fn move_focus_vertical(&mut self, upwards: bool) -> Option<usize> {
        let (row_index, column_index) = self.focused_cell()?;
        let target_row_index = if upwards {
            row_index.checked_sub(1)?
        } else {
            let next_index = row_index + 1;

            if next_index >= self.cell_handles.len() {
                return None;
            }

            next_index
        };

        let current_cell = &self.cell_handles[row_index][column_index];
        // Rows can have different cell counts. Clamp to the last available
        // column so vertical navigation can enter a shorter target row.
        let column_index = column_index.min(self.cell_handles[target_row_index].len() - 1);
        let target_cell = &self.cell_handles[target_row_index][column_index];
        // The ensuing cell-focus handoff supplies invalidation for the whole table.
        let _ = current_cell.clear_focus();

        if !target_cell.focus_first() {
            return None;
        }

        Some(target_row_index)
    }

    fn sync_row_focus(&self) {
        if let Some((row_index, _)) = self.focused_cell() {
            self.interaction.row_focused(row_index);
        }
    }
}

impl<Message: 'static, I: TableBodyInteraction<Message>> Widget<Message>
    for EditableTableBody<Message, I>
{
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match &event {
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = *position;
                let hovered_row = self.row_at_position(*position);
                self.interaction.hovered_row_changed(hovered_row);
                // Physical dragging stays with its originating row; passive
                // position refresh still follows the actual hover target.
                let target_row =
                    if matches!(event, Event::CursorMoved { .. }) && self.captures_pointer() {
                        self.pressed_row
                    } else {
                        hovered_row
                    };

                let mut update = self.clear_pointer_state_except(target_row);

                if let Some(row_index) = target_row {
                    let row_update = self.row_handles[row_index].handle_event(event);
                    update.needs_redraw |= row_update.needs_redraw;

                    if update.message.is_none() {
                        update.message = row_update.message;
                    }
                }

                return update;
            }
            Event::CursorLeft => {
                self.interaction.hovered_row_changed(None);

                if !self.captures_pointer() {
                    self.pressed_row = None;
                }

                return self.clear_pointer_state_except(None);
            }

            Event::MouseInput {
                button: MouseButton::Left,
                state,
                position,
                ..
            } => {
                if let Some(position) = position {
                    self.cursor_position = *position;
                }
                let target_row = self.row_at_position(self.cursor_position);
                self.interaction.hovered_row_changed(target_row);

                let active_row = match state {
                    ElementState::Pressed => {
                        self.pressed_row = target_row;
                        target_row
                    }
                    ElementState::Released => self.pressed_row.take().or(target_row),
                };

                let mut update = self.clear_pointer_state_except(active_row);

                let row_update = match state {
                    ElementState::Pressed => self.root.press_child(active_row, event),
                    ElementState::Released => active_row.map_or_else(Update::none, |index| {
                        self.row_handles[index].handle_event(event)
                    }),
                };
                update.needs_redraw |= row_update.needs_redraw;
                if update.message.is_none() {
                    update.message = row_update.message;
                }

                return update;
            }
            _ => {}
        }

        let vertical = match &event {
            Event::KeyboardInput(key) if key.state == ElementState::Pressed => {
                match key.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowUp) => Some(true),
                    Key::Named(NamedKey::ArrowDown) => Some(false),
                    _ => None,
                }
            }
            Event::Edit {
                command:
                    EditCommand::Move {
                        movement: Movement::Up | Movement::UpOrStart,
                        ..
                    },
                ..
            } => Some(true),
            Event::Edit {
                command:
                    EditCommand::Move {
                        movement: Movement::Down | Movement::DownOrEnd,
                        ..
                    },
                ..
            } => Some(false),
            _ => None,
        };

        if let Some(up) = vertical {
            return match self.move_focus_vertical(up) {
                Some(row) => Update::redraw_with(self.interaction.select_row(row)),
                None => Update::none(),
            }
            .handled_key();
        }

        self.root.handle_event(event)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.root.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        // The root column has one child per row. Subcontrols can take focus
        // through actions other than Focus, so observe the addressed row across
        // dispatch. An edit that leaves focus in place preserves multi-selection.
        let row = path
            .first()
            .and_then(|&index| self.row_handles.get(index).map(|row| (index, row)));
        let was_focused = row.is_some_and(|(_, row)| row.has_focus());
        let update = self.root.handle_accessibility_action(path, request);
        if let Some((index, row)) = row
            && !was_focused
            && row.has_focus()
        {
            self.interaction.row_focused(index);
        }
        update
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.root.set_viewport(viewport);
    }

    fn captures_pointer(&self) -> bool {
        // Only the row that received the press can own this gesture. Avoid an
        // O(row count) search on every pointer move through a large split list.
        self.pressed_row
            .is_some_and(|row| self.row_handles[row].captures_pointer())
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.root.tab_start()
    }

    fn has_focus(&self) -> bool {
        self.root.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.root.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        let changed = self.root.focus_first();

        if changed {
            self.sync_row_focus();
        }

        changed
    }

    fn focus_last(&mut self) -> bool {
        let changed = self.root.focus_last();

        if changed {
            self.sync_row_focus();
        }

        changed
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        let previous_row = self.focused_cell().map(|(row_index, _)| row_index);
        let changed = self.root.advance_focus_within(backwards);

        if changed {
            let next_row = self.focused_cell().map(|(row_index, _)| row_index);

            if let Some(row) = next_row
                && next_row != previous_row
            {
                self.interaction.row_focused(row);
            }
        }

        changed
    }

    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.root.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        self.root.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.root.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<crate::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.row_at_position(position)
            .is_some_and(|row| self.row_handles[row].contains_focused_text(position))
    }

    fn editing(&self) -> Option<EditingContext> {
        self.root.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.root.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}
