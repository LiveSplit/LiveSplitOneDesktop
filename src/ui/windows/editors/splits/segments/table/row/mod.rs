//! Owns a segment/group row's cells, selection gestures and row painting.
//! It does not manage table-wide focus traversal or scrolling. Callers provide
//! matching row data and input handles, and keep selection/menu handles confined
//! to the UI thread; actions remain the editor controller's responsibility.
//! Icon text captures the supplied owner at construction; row backgrounds and
//! section dividers sample that reader at draw time without rebuilding cells.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::{EditorControls, fixed_size::FixedSize},
        windows::editors::splits::{
            segments::{
                EditorRowTarget, SegmentCellChrome, SegmentCommand, SelectedSegmentHandle,
                table::{
                    SEGMENT_TABLE_ICON_CELL_WIDTH, SEGMENT_TABLE_NAME_MIN_WIDTH,
                    SegmentRowControls, SegmentsTableRowData, TableRowInputs, TimeColumns,
                    icon::segments_table_icon_cell, row_height, segments_table_columns_rect,
                },
            },
            shell::action::{SplitsEditorAction, SplitsEditorCommand},
        },
    },
};
use livesplit_core::run::editor::SelectionState;
use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    accessibility::rect_to_accesskit,
    accesskit::{ActionRequest, Node, NodeId, Role},
    command_modifier_active, context_menu_mouse_requested,
    drawing::draw_vertical_gradient_rect,
    graphics::{Canvas, Paint, Point, Rect},
    input::{CursorIcon, ElementState, ModifiersState, MouseButton},
    theme::AppearanceHandle,
    widgets::{
        Event, Flexible, Insets, Measure, Padding, Row, Slot, SlotHandle, TabStart,
        TextInputHandle, Update, VerticalAlign, Widget,
    },
};

pub struct SegmentsTableRowWidget {
    row: SegmentsTableRowData,
    language: LanguageHandle,
    row_index: usize,
    name: TextInputHandle<SegmentCellChrome>,
    selected_segment: SelectedSegmentHandle,
    content: Row<SplitsEditorAction>,
    // The body routes pointer events by this same uniform row height.
    height: f32,
    rect: Rect,
    // The viewport clips the row background to the table border. Its narrower
    // cell clip also applies to Skia text and native AppKit fields during a pan.
    cell_viewport: Option<Rect>,
    hovered: bool,
    cursor_position: Point,
    modifiers: ModifiersState,
    // Keep only derived paint data here, declared last so it drops last. Publication must not reconstruct focused text controllers.
    appearance: AppearanceHandle,
}

impl SegmentsTableRowWidget {
    pub fn new(
        row: SegmentsTableRowData,
        row_index: usize,
        selected_segment: SelectedSegmentHandle,
        inputs: TableRowInputs,
        segment_icon_menu: SegmentRowControls,
        language: LanguageHandle,
        appearance: AppearanceHandle,
    ) -> (Self, Vec<SlotHandle<SplitsEditorAction>>) {
        let height = row_height(appearance.get());
        let widths = TimeColumns::new(appearance.get());
        let controls = segment_icon_menu.controls.clone();
        // Icons now own keyboard focus too. Include the same retained slot in
        // traversal and column identity so Up/Down can leave an icon cell and
        // group-row focus still selects its semantic target.
        let icon = SlotHandle::new(segments_table_icon_cell(
            row.target,
            row.icon.clone(),
            row.has_explicit_icon,
            segment_icon_menu,
            language.clone(),
            appearance.get(),
        ));
        let mut content = Row::new()
            .spacing(0.0)
            .vertical_align(VerticalAlign::Center)
            .push(Slot::new(icon.clone()));

        let mut cell_handles = vec![icon];

        let name = match &inputs {
            TableRowInputs::Segment(inputs) => inputs.name.clone(),
            TableRowInputs::Group(name) => name.clone(),
        };
        match inputs {
            TableRowInputs::Segment(row_inputs) => {
                let name_cell = segments_table_name_input_cell(
                    row_inputs.name,
                    row.is_indented,
                    &controls,
                    height,
                );
                let split_time_cell = segments_table_time_input_cell(
                    row_inputs.split_time,
                    &controls,
                    widths.time,
                    height,
                );
                let segment_time_cell = segments_table_time_input_cell(
                    row_inputs.segment_time,
                    &controls,
                    widths.time,
                    height,
                );
                let best_segment_time_cell = segments_table_time_input_cell(
                    row_inputs.best_segment_time,
                    &controls,
                    widths.time,
                    height,
                );
                cell_handles.extend([
                    name_cell.1,
                    split_time_cell.1,
                    segment_time_cell.1,
                    best_segment_time_cell.1,
                ]);
                content = content
                    .push(name_cell.0)
                    .push(split_time_cell.0)
                    .push(segment_time_cell.0)
                    .push(best_segment_time_cell.0);

                for handle in row_inputs.comparison_times {
                    let comparison_cell = segments_table_time_input_cell(
                        handle,
                        &controls,
                        widths.comparison,
                        height,
                    );
                    cell_handles.push(comparison_cell.1);
                    content = content.push(comparison_cell.0);
                }
            }
            TableRowInputs::Group(group_name) => {
                let cell = segments_table_name_input_cell(group_name, false, &controls, height);
                cell_handles.push(cell.1);
                content = content.push(cell.0);
            }
        }

        (
            Self {
                row,
                language,
                row_index,
                name,
                selected_segment,
                content,
                height,
                rect: Rect::new_empty(),
                cell_viewport: None,
                hovered: false,
                cursor_position: Point::new(0.0, 0.0),
                modifiers: ModifiersState::default(),
                appearance,
            },
            cell_handles,
        )
    }

    fn contains_cursor(&self) -> bool {
        self.cursor_position.x >= self.rect.left
            && self.cursor_position.x < self.rect.right
            && self.cursor_position.y >= self.rect.top
            && self.cursor_position.y < self.rect.bottom
    }

    fn contains_icon_cursor(&self) -> bool {
        self.cursor_position.x >= self.rect.left
            && self.cursor_position.x < (self.rect.left + SEGMENT_TABLE_ICON_CELL_WIDTH)
            && self.cursor_position.y >= self.rect.top
            && self.cursor_position.y < self.rect.bottom
    }

    fn is_selected(&self) -> bool {
        self.selected_segment.is_target_selected(self.row.target)
    }

    fn primary_selection(&self, state: ElementState) -> Option<SplitsEditorCommand> {
        // Text editing starts on the press. Waiting for a click to complete
        // would leave the old row selected if the user drags out of this one.
        (state == ElementState::Pressed && self.contains_cursor() && !self.contains_icon_cursor())
            .then(|| self.selection_action())
    }

    fn should_preserve_focus_on_click(&self) -> bool {
        command_modifier_active(self.modifiers)
            && match self.row.target {
                EditorRowTarget::Segment(index) => {
                    self.selected_segment.selection_state(index) == SelectionState::Selected
                }
                EditorRowTarget::Group(index) => self.selected_segment.is_group_selected(index),
            }
    }

    fn selection_action(&self) -> SplitsEditorCommand {
        let index = match self.row.target {
            EditorRowTarget::Segment(index) => index,
            EditorRowTarget::Group(index) => {
                return if self.modifiers.shift_key() {
                    SplitsEditorCommand::Segments(SegmentCommand::SelectGroupRange(index))
                } else if command_modifier_active(self.modifiers) {
                    SplitsEditorCommand::Segments(SegmentCommand::ToggleGroup(index))
                } else {
                    SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(index))
                };
            }
        };

        let selection_state = self.selected_segment.selection_state(index);

        if self.modifiers.shift_key() {
            SplitsEditorCommand::Segments(SegmentCommand::SelectSegmentRange(index))
        } else if command_modifier_active(self.modifiers) {
            if selection_state == SelectionState::Selected {
                SplitsEditorCommand::Segments(SegmentCommand::UnselectSegment(index))
            } else {
                SplitsEditorCommand::Segments(SegmentCommand::SelectSegmentAdditionally(index))
            }
        } else {
            SplitsEditorCommand::Segments(SegmentCommand::SelectSegment(index))
        }
    }
}

impl Widget<SplitsEditorAction> for SegmentsTableRowWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorAction> {
        if let Event::TextDrop(drop) = event {
            let update = self.content.handle_event(event);
            if drop.is_insertion() && drop.accepted() && self.rect.contains(drop.position()) {
                self.selected_segment.request_focus(self.row.target);
            }
            return update;
        }
        match event {
            Event::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                self.content.handle_event(event)
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                let mut content_update = self.content.handle_event(event.clone());
                self.cursor_position = position;
                let hovered = self.contains_cursor();
                let changed = self.hovered != hovered;
                self.hovered = hovered;
                content_update.needs_redraw |= changed;
                content_update
            }
            Event::CursorLeft => {
                let mut content_update = self.content.handle_event(event.clone());
                let changed = self.hovered;
                self.hovered = false;
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                content_update.needs_redraw |= changed;
                content_update
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
                position,
                ..
            } => {
                if let Some(position) = position {
                    self.cursor_position = position;
                }

                let selection = self.primary_selection(state);
                let mut update = if selection.is_some() && self.should_preserve_focus_on_click() {
                    Update::none()
                } else {
                    self.content.handle_event(event)
                };

                if let Some(selection) = selection {
                    update.message = Some(selection.with_language(&self.language));
                    update.needs_redraw = true;
                }
                update
            }
            Event::MouseInput {
                state,
                button,
                position,
                ..
            } if context_menu_mouse_requested(state, button) => {
                if let Some(position) = position {
                    self.cursor_position = position;
                }

                let entering = self.contains_cursor()
                    && !self.contains_icon_cursor()
                    && (!self.content.has_focus() || !self.is_selected());
                let update = self.content.handle_event(event);
                // Opening Paste on a different field moves the text caret there.
                // Opening the icon menu is independent of the row's text.
                if entering && self.content.editing().is_some() {
                    self.selected_segment.request_focus(self.row.target);
                }
                update
            }
            _ => self.content.handle_event(event),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        // Keep the same action paths and tab stops. The group gives the
        // individual fields row context even when several values are empty.
        let mut children = Vec::new();
        self.content
            .append_accessibility(builder, path, &mut children);
        if children.is_empty() {
            return;
        }

        let mut row = Node::new(Role::Group);
        row.set_bounds(rect_to_accesskit(self.rect));
        row.set_label(
            resolve(Label::NumberedRow, self.language.get())
                .replace("{number}", &(self.row_index + 1).to_string()),
        );
        self.name.with_field_mut(|field| {
            let name = if field.input.text().is_empty() {
                &field.data.placeholder
            } else {
                field.input.text()
            };
            if !name.is_empty() {
                row.set_description(name);
            }
        });
        nodes.push(builder.push_node(path, row, children));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<SplitsEditorAction> {
        self.content.handle_accessibility_action(path, request)
    }

    // The row's fields need the table's visible clip. Where a native view
    // presents a field (AppKit text on macOS), that view is clipped only to
    // this viewport, not to the table's canvas clip, so without it the field
    // text would show outside the table while its rows scroll.
    fn set_viewport(&mut self, viewport: Rect) {
        self.cell_viewport = Some(viewport);
        self.content.set_viewport(viewport);
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.content.tab_start()
    }

    fn has_focus(&self) -> bool {
        self.content.has_focus()
    }

    fn captures_pointer(&self) -> bool {
        self.content.captures_pointer()
    }

    fn clear_focus(&mut self) -> bool {
        self.content.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.content.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.content.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.content.advance_focus_within(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.content.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        // Propagate measurement failure; the wrapper determines its own reserved size.
        let _ = self.content.measure(fonts, available_width)?;
        Ok(Measure {
            width: available_width.max(0.0),
            height: self.height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        // The background spans `rect`; the cells end before the scrollbar.
        self.rect = rect;
        self.content
            .layout(fonts, segments_table_columns_rect(rect))
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        // One consistent observation supplies every live role in this row. The
        // reader neither resolves preferences nor schedules additional frames.
        let appearance = self.appearance.get();

        if self.is_selected() {
            let (top, bottom) = if self.hovered {
                (
                    appearance.selected_row_hover_top_color(),
                    appearance.selected_row_hover_bottom_color(),
                )
            } else {
                (
                    appearance.selected_row_top_color(),
                    appearance.selected_row_bottom_color(),
                )
            };

            draw_vertical_gradient_rect(canvas, self.rect, top, bottom);
        } else if self.hovered {
            let mut background = Paint::default();
            background.set_anti_alias(true);
            background.set_color(appearance.hover_row_color());
            canvas.draw_rect(self.rect, &background);
        } else if self.row_index.is_multiple_of(2) {
            let mut background = Paint::default();
            background.set_anti_alias(true);
            background.set_color(appearance.light_row_color());
            canvas.draw_rect(self.rect, &background);
        } else {
            let mut background = Paint::default();
            background.set_anti_alias(true);
            background.set_color(appearance.dark_row_color());
            canvas.draw_rect(self.rect, &background);
        }

        if self.row.starts_new_section {
            let mut paint = Paint::default();
            let text = appearance.text_color();
            paint.set_color(if appearance.has_high_contrast() {
                text
            } else {
                text.with_a(70)
            });

            canvas.draw_line(
                (self.rect.left, self.rect.top),
                (self.rect.right, self.rect.top),
                &paint,
            );
        }

        // Normally the columns end before the lane. Only a horizontally
        // overflowing row needs an additional clip to keep its cells clear
        // of the scrollbar while its selection still paints to the border.
        if let Some(clip) = self.cell_viewport
            && segments_table_columns_rect(self.rect).right > clip.right
        {
            let save = canvas.save();
            canvas.clip_rect(clip, false);
            let result = self.content.draw(canvas, fonts, caret_visible);
            canvas.restore_to_count(save);
            result
        } else {
            self.content.draw(canvas, fonts, caret_visible)
        }
    }

    fn ime_allowed(&self) -> bool {
        self.content.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.content.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        // A modifier press that removes a selected row belongs to the row,
        // even when its text field lies directly under the pointer.
        !self.should_preserve_focus_on_click() && self.content.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.content.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.content.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.content.cursor_icon()
    }
}

fn segments_table_name_input_cell(
    handle: TextInputHandle<SegmentCellChrome>,
    indented: bool,
    controls: &EditorControls,
    height: f32,
) -> (Flexible<SplitsEditorAction>, SlotHandle<SplitsEditorAction>) {
    let slot = SlotHandle::new(controls.retained_input(handle));
    (
        Flexible::new(Padding::new(
            Insets {
                left: if indented { 24.0 } else { 0.0 },
                ..Insets::default()
            },
            Slot::new(slot.clone()),
        ))
        .grow(1.0)
        .min_width(SEGMENT_TABLE_NAME_MIN_WIDTH)
        .min_height(height),
        slot,
    )
}

fn segments_table_time_input_cell(
    handle: TextInputHandle<SegmentCellChrome>,
    controls: &EditorControls,
    width: f32,
    height: f32,
) -> (
    FixedSize<SplitsEditorAction>,
    SlotHandle<SplitsEditorAction>,
) {
    let slot = SlotHandle::new(controls.retained_input(handle));
    (FixedSize::new(Slot::new(slot.clone()), width, height), slot)
}

#[cfg(test)]
mod appearance_tests;
#[cfg(all(test, windows))]
mod tsf_tests;
