//! Owns table-row assembly, pointer dispatch and vertical cell focus.
//! Individual row selection/painting and viewport scrolling live in sibling
//! modules. Snapshot identities must index the caller's segment/group handles;
//! presentation row positions are kept separate from those semantic identities.
//! The caller's UI-thread language reader travels with emitted widget actions;
//! cloning it occurs only during construction or event delivery, never drawing.
//! The owner appearance reader travels to row construction/painting only, not
//! event routing; cloning it is bounded by the number of constructed rows.

use livesplit_gui::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult,
    accesskit::ActionRequest,
    skia_safe::{Canvas, Point, Rect},
    theme::AppearanceHandle,
    widgets::{
        Column, Widget, WidgetEvent, WidgetMeasure, WidgetSlot, WidgetSlotHandle, WidgetUpdate,
    },
    winit::{
        cursor::CursorIcon,
        event::{ElementState, MouseButton},
        keyboard::{Key, NamedKey},
    },
};

use super::{
    EditorRowTarget, HoveredSegmentRowHandle, SEGMENT_TABLE_ROW_HEIGHT, SegmentsTableData,
    SegmentsTableInputs, SelectedSegmentHandle, SplitsEditorAction, TableRowInputs,
    row::SegmentsTableRowWidget,
};
use crate::localization::LanguageHandle;

// FIXME: This custom segment table duplicates a lot of behavior that belongs in
// the generic GUI framework: scroll hit testing, keyboard focus movement,
// row/column layout, hover tracking, and "focused cell into view" behavior.
// Extract the reusable table mechanics into `livesplit-gui` and let the splits
// editor provide only row data, cell widgets, and run-editor-specific commands.
pub(super) struct SegmentsTableBodyWidget {
    root: Column<SplitsEditorAction>,
    language: LanguageHandle,
    row_handles: Vec<WidgetSlotHandle<SplitsEditorAction>>,
    cell_handles: Vec<Vec<WidgetSlotHandle<SplitsEditorAction>>>,
    row_indices: Vec<EditorRowTarget>,
    hovered_row: HoveredSegmentRowHandle,
    selected_segment: SelectedSegmentHandle,
    rect: Rect,
    cursor_position: Point,
    pressed_row: Option<usize>,
}

impl SegmentsTableBodyWidget {
    pub(super) fn new(
        data: &SegmentsTableData,
        inputs: SegmentsTableInputs<'_>,
        hovered_row: HoveredSegmentRowHandle,
        selected_segment: SelectedSegmentHandle,
        segment_icon_menu: super::SegmentIconMenuHandles,
        language: LanguageHandle,
        appearance: AppearanceHandle,
    ) -> Self {
        let mut root = Column::new().spacing(0.0);
        let mut row_handles = Vec::with_capacity(data.rows.len());
        let mut cell_handles = Vec::with_capacity(data.rows.len());
        let mut row_indices = Vec::with_capacity(data.rows.len());

        for (row_index, row) in data.rows.iter().enumerate() {
            let (row_widget, row_cell_handles) = SegmentsTableRowWidget::new(
                row.clone(),
                row_index % 2 == 0,
                selected_segment.clone(),
                match row.target {
                    EditorRowTarget::Segment(index) => {
                        TableRowInputs::Segment(inputs.segments[index].clone())
                    }
                    EditorRowTarget::Group(index) => {
                        TableRowInputs::Group(inputs.groups[index].clone())
                    }
                },
                segment_icon_menu.clone(),
                language.clone(),
                appearance.clone(),
            );
            let row_handle = WidgetSlotHandle::new(row_widget);
            root = root.push(WidgetSlot::new(row_handle.clone()));
            row_handles.push(row_handle);
            cell_handles.push(row_cell_handles);
            row_indices.push(row.target);
        }

        Self {
            root,
            language,
            row_handles,
            cell_handles,
            row_indices,
            hovered_row,
            selected_segment,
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

        let row = ((position.y - self.rect.top) / SEGMENT_TABLE_ROW_HEIGHT).floor() as usize;
        (row < self.row_handles.len()).then_some(row)
    }

    fn clear_pointer_state_except(
        &self,
        target_row: Option<usize>,
    ) -> WidgetUpdate<SplitsEditorAction> {
        let mut update = WidgetUpdate::none();
        for (row_index, row_handle) in self.row_handles.iter().enumerate() {
            if Some(row_index) == target_row {
                continue;
            }
            let row_update = row_handle.handle_event(WidgetEvent::CursorLeft);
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
                    .position(WidgetSlotHandle::has_focus)
                    .map(|column_index| (row_index, column_index))
            })
    }

    fn move_focus_vertical(&mut self, upwards: bool) -> Option<EditorRowTarget> {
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
        // Headers only have a name cell; moving up from a time field must
        // land there instead of indexing a nonexistent header time field.
        let column_index = column_index.min(self.cell_handles[target_row_index].len() - 1);
        let target_cell = &self.cell_handles[target_row_index][column_index];
        let _ = current_cell.clear_focus();
        if !target_cell.focus_first() {
            return None;
        }

        Some(self.row_indices[target_row_index])
    }

    fn sync_selected_segment_from_focus(&self) {
        if let Some((row_index, _)) = self.focused_cell() {
            match self.row_indices[row_index] {
                EditorRowTarget::Segment(index) => self.selected_segment.set_active_only(index),
                EditorRowTarget::Group(index) => self.selected_segment.request_group_focus(index),
            }
        }
    }
}

impl Widget<SplitsEditorAction> for SegmentsTableBodyWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<SplitsEditorAction> {
        match &event {
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = *position;
                let target_row = self.row_at_position(*position);
                self.hovered_row
                    .set(target_row.map(|row_index| self.row_indices[row_index]));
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
            WidgetEvent::CursorLeft => {
                self.hovered_row.set(None);
                self.pressed_row = None;
                return self.clear_pointer_state_except(None);
            }
            WidgetEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let target_row = self.row_at_position(self.cursor_position);
                let active_row = match state {
                    ElementState::Pressed => {
                        self.pressed_row = target_row;
                        target_row
                    }
                    ElementState::Released => self.pressed_row.take().or(target_row),
                };

                let mut update = self.clear_pointer_state_except(active_row);
                if let Some(row_index) = active_row {
                    let row_update = self.row_handles[row_index].handle_event(event);
                    update.needs_redraw |= row_update.needs_redraw;
                    if update.message.is_none() {
                        update.message = row_update.message;
                    }
                }
                return update;
            }
            _ => {}
        }

        if let WidgetEvent::KeyboardInput(key_event) = &event
            && key_event.state == ElementState::Pressed
        {
            let move_up = matches!(
                key_event.logical_key.as_ref(),
                Key::Named(NamedKey::ArrowUp)
            );
            let move_down = matches!(
                key_event.logical_key.as_ref(),
                Key::Named(NamedKey::ArrowDown)
            );

            if move_up || move_down {
                if let Some(target_row_index) = self.move_focus_vertical(move_up) {
                    return WidgetUpdate::redraw_with(
                        target_row_index.select().with_language(&self.language),
                    );
                }

                return WidgetUpdate::none();
            }
        }

        self.root.handle_event(event)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<livesplit_gui::accesskit::NodeId>,
    ) {
        self.root.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<SplitsEditorAction> {
        self.root.handle_accessibility_action(path, request)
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
            self.sync_selected_segment_from_focus();
        }
        changed
    }

    fn focus_last(&mut self) -> bool {
        let changed = self.root.focus_last();
        if changed {
            self.sync_selected_segment_from_focus();
        }
        changed
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        let previous_row = self.focused_cell().map(|(row_index, _)| row_index);
        let changed = self.root.advance_focus_within(backwards);
        if changed {
            let next_row = self.focused_cell().map(|(row_index, _)| row_index);
            if next_row != previous_row {
                self.sync_selected_segment_from_focus();
            }
        }
        changed
    }

    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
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

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.root.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}
