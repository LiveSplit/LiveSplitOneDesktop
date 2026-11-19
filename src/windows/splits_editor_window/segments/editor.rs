//! Segment draft validation, core edits and selection restoration for one borrow.
//!
//! This code owns no native window or sibling feature. The shell must commit
//! drafts before dispatching selection-changing input and end the borrow before
//! rebuilding widgets, keeping row identities valid throughout a commit.

use crate::windows::splits_editor_window::{
    segments::{
        PendingSegmentCellCommit, SegmentCellChrome, SegmentCellKind, SegmentsEdit,
        segment_cell_input_handle, segment_row_input_handles_from_values,
    },
    util::{
        RunEditorStateExt, active_segment_index, sync_segment_cell_invalid_state,
        sync_segment_text_input, take_segment_cell_pending_value,
    },
};
use livesplit_core::run::editor::{
    ButtonsState as RunEditorButtonsState, RowState as RunEditorRow, State as RunEditorState,
};
use livesplit_gui::{diagnostics, widgets::TextInputHandle};

impl SegmentsEdit<'_> {
    /// Commit every visible edit while row, comparison and timing-method
    /// identities still match the fields. Menu and accessibility actions can
    /// change those identities without first moving focus through the grid.
    pub fn commit_segment_drafts(&mut self) {
        let mut commits = Vec::new();
        let mut collect = |handle: &TextInputHandle<SegmentCellChrome>| {
            handle.with_field_mut(|field| {
                // The displayed text supersedes any earlier queued blur, even
                // if an edit restored the stored value before this command.
                field.data.pending_value.borrow_mut().take();
                if field.input.text() != field.data.stored_value.borrow().as_str() {
                    commits.push(PendingSegmentCellCommit {
                        row_index: field.data.row_index,
                        kind: field.data.kind,
                        value: field.input.text().to_owned(),
                    });
                }
            });
        };

        for handle in &self.state.group_names {
            collect(handle);
        }

        for row in &self.state.segment_rows {
            for handle in [
                &row.name,
                &row.split_time,
                &row.segment_time,
                &row.best_segment_time,
            ] {
                collect(handle);
            }

            for handle in &row.comparison_times {
                collect(handle);
            }
        }

        if commits.is_empty() {
            return;
        }

        let state = self.editor_state();

        for commit in commits {
            if commit.kind == SegmentCellKind::GroupName {
                let name = (!commit.value.is_empty()).then_some(commit.value);

                if let Err(error) = self.editor.rename_segment_group(commit.row_index, name) {
                    diagnostics::report(format_args!(
                        "Cannot commit segment group {} name: {error}",
                        commit.row_index
                    ));
                }
            } else {
                self.editor.select_only(commit.row_index);
                self.apply_pending_segment_commit(commit, &state.comparison_names);
            }
        }

        // A commit may temporarily activate a different owner (for example
        // a focused row preserved by Ctrl selection). Restore the selection
        // before the caller acts on it.
        let active = active_segment_index(&state);
        self.editor.select_only(active);

        for segment in state
            .segments()
            .filter(|s| s.selected.is_selected_or_active() && s.segment_index != active)
        {
            self.editor.select_additionally(segment.segment_index);
        }

        self.editor.select_additionally(active);
        let state = self.editor_state();
        self.sync_segment_inputs_from_editor(&state);
        self.sync_selection_state_from_editor(&state);
    }

    pub fn sync_segment_inputs_from_editor(&mut self, state: &RunEditorState) {
        let groups = state.rows.iter().filter_map(|row| match row {
            RunEditorRow::SegmentGroup(group) => Some(group),
            _ => None,
        });

        // Reuse name handles across selection changes so focus, drafts, and undo
        // survive. Empty explicit names display core's inherited name as a hint.
        for group in groups {
            if self.state.group_names.len() <= group.group_index {
                self.state.group_names.push(segment_cell_input_handle(
                    String::new(),
                    SegmentCellKind::GroupName,
                    group.group_index,
                    self.state.selected_segment.clone(),
                    false,
                    self.appearance,
                ));
            }

            let handle = &self.state.group_names[group.group_index];
            sync_segment_text_input(handle, group.explicit_name.as_deref().unwrap_or(""));
            handle.with_field_mut(|field| field.data.placeholder.clone_from(&group.name));
        }

        self.state
            .group_names
            .truncate(self.editor.run().segment_groups().groups().len());

        if self.state.segment_rows.len() != state.segments().count()
            || self
                .state
                .segment_rows
                .iter()
                .zip(state.segments())
                .any(|(row, segment)| row.comparison_times.len() != segment.comparison_times.len())
        {
            self.state.segment_rows = state
                .segments()
                .map(|segment| {
                    segment_row_input_handles_from_values(
                        segment,
                        self.state.selected_segment.clone(),
                        self.appearance,
                    )
                })
                .collect();
            return;
        }

        for (row, segment) in self.state.segment_rows.iter().zip(state.segments()) {
            sync_segment_text_input(&row.name, &segment.name);
            sync_segment_text_input(&row.split_time, &segment.split_time);
            row.segment_time.with_field_mut(|field| {
                field.data.highlight_as_best_segment =
                    segment.segment_time == segment.best_segment_time;
            });
            sync_segment_text_input(&row.segment_time, &segment.segment_time);
            sync_segment_text_input(&row.best_segment_time, &segment.best_segment_time);

            for (handle, time) in row.comparison_times.iter().zip(&segment.comparison_times) {
                sync_segment_text_input(handle, time);
            }
        }
    }

    fn sync_action_buttons(&self, buttons: &RunEditorButtonsState) {
        // The caller synchronizes the whole view, covering all action-state changes.
        let _ = self.state.action_buttons.remove.set(buttons.can_remove);
        let _ = self
            .state
            .action_buttons
            .create_group
            .set(buttons.can_create_segment_group);
        let _ = self
            .state
            .action_buttons
            .remove_group
            .set(buttons.can_remove_segment_groups);
        let _ = self.state.action_buttons.move_up.set(buttons.can_move_up);
        let _ = self
            .state
            .action_buttons
            .move_down
            .set(buttons.can_move_down);
    }

    pub fn sync_selection_state_from_editor(&self, state: &RunEditorState) {
        self.state.selected_segment.groups.replace(
            state
                .rows
                .iter()
                .filter_map(|row| match row {
                    RunEditorRow::SegmentGroup(group) => Some(group.selected),
                    _ => None,
                })
                .collect(),
        );

        self.state.selected_segment.set_states(
            state
                .segments()
                .map(|segment| segment.selected.clone())
                .collect(),
        );

        self.sync_action_buttons(&state.buttons);
    }

    pub fn sync_editor_selection_from_selected_row(&mut self) -> bool {
        // Tab focus does not emit a mouse selection action. Consume its group
        // identity here after the previous cell's blur has committed.
        if let Some(index) = self.state.selected_segment.focused_group.take() {
            return self.editor.select_segment_group(index).is_ok();
        }

        let Some(selected_index) = self.state.selected_segment.active_index() else {
            return false;
        };

        let state = self.editor_state();

        if active_segment_index(&state) == selected_index {
            return false;
        }

        self.editor.select_only(selected_index);
        true
    }

    pub fn sync_editor_from_segment_inputs(&mut self) -> bool {
        let Some(pending_commit) = self.take_pending_segment_commit() else {
            return false;
        };

        if pending_commit.kind == SegmentCellKind::GroupName {
            let name = (!pending_commit.value.is_empty()).then_some(pending_commit.value);

            if let Err(error) = self
                .editor
                .rename_segment_group(pending_commit.row_index, name)
            {
                diagnostics::report(format_args!(
                    "Cannot commit segment group {} name: {error}",
                    pending_commit.row_index
                ));
            }

            let state = self.editor_state();
            self.sync_segment_inputs_from_editor(&state);
            return true;
        }

        let state = self.editor_state();

        if active_segment_index(&state) != pending_commit.row_index {
            self.editor.select_only(pending_commit.row_index);
        }

        self.apply_pending_segment_commit(pending_commit, &state.comparison_names);

        let state = self.editor_state();
        self.sync_segment_inputs_from_editor(&state);
        true
    }

    pub fn sync_segment_input_validation(&mut self) -> bool {
        let mut changed = false;
        // One cell read serves the whole validation pass; unchanged fields still
        // skip parsing and no row needs to observe application preferences itself.
        let lang = self.language.get();

        for row in &self.state.segment_rows {
            changed |= sync_segment_cell_invalid_state(&row.name, lang);
            changed |= sync_segment_cell_invalid_state(&row.split_time, lang);
            changed |= sync_segment_cell_invalid_state(&row.segment_time, lang);
            changed |= sync_segment_cell_invalid_state(&row.best_segment_time, lang);

            for handle in &row.comparison_times {
                changed |= sync_segment_cell_invalid_state(handle, lang);
            }
        }

        changed
    }

    fn apply_pending_segment_commit(
        &mut self,
        pending_commit: PendingSegmentCellCommit,
        comparison_names: &[String],
    ) {
        let state = self.editor_state();
        let Some(segment) = state
            .segments()
            .find(|segment| segment.segment_index == pending_commit.row_index)
        else {
            return;
        };

        match pending_commit.kind {
            SegmentCellKind::GroupName => {
                unreachable!("group names commit without selecting a segment")
            }
            SegmentCellKind::Name => {
                if pending_commit.value != segment.name {
                    self.editor.active_segment().set_name(pending_commit.value);
                }
            }
            SegmentCellKind::SplitTime => {
                if pending_commit.value != segment.split_time {
                    // Invalid drafts are marked by validation; rejection retains the stored time.
                    let _ = self
                        .editor
                        .active_segment()
                        .parse_and_set_split_time(&pending_commit.value, self.language.get());
                }
            }
            SegmentCellKind::SegmentTime => {
                if pending_commit.value != segment.segment_time {
                    // Invalid drafts are marked by validation; rejection retains the stored time.
                    let _ = self
                        .editor
                        .active_segment()
                        .parse_and_set_segment_time(&pending_commit.value, self.language.get());
                }
            }
            SegmentCellKind::BestSegmentTime => {
                if pending_commit.value != segment.best_segment_time {
                    // Invalid drafts are marked by validation; rejection retains the stored time.
                    let _ = self
                        .editor
                        .active_segment()
                        .parse_and_set_best_segment_time(
                            &pending_commit.value,
                            self.language.get(),
                        );
                }
            }
            SegmentCellKind::ComparisonTime(comparison_index) => {
                let current_time = segment
                    .comparison_times
                    .get(comparison_index)
                    .map_or("", String::as_str);

                if pending_commit.value != current_time
                    && let Some(comparison_name) = comparison_names.get(comparison_index)
                {
                    // Invalid drafts are marked by validation; rejection retains the stored time.
                    let _ = self.editor.active_segment().parse_and_set_comparison_time(
                        comparison_name,
                        &pending_commit.value,
                        self.language.get(),
                    );
                }
            }
        }
    }

    fn take_pending_segment_commit(&self) -> Option<PendingSegmentCellCommit> {
        for (index, handle) in self.state.group_names.iter().enumerate() {
            if let Some(value) = take_segment_cell_pending_value(handle) {
                return Some(PendingSegmentCellCommit {
                    row_index: index,
                    kind: SegmentCellKind::GroupName,
                    value,
                });
            }
        }

        for row in &self.state.segment_rows {
            if let Some(value) = take_segment_cell_pending_value(&row.name) {
                return Some(row.name.with_field_mut(|field| PendingSegmentCellCommit {
                    row_index: field.data.row_index,
                    kind: field.data.kind,
                    value,
                }));
            }

            if let Some(value) = take_segment_cell_pending_value(&row.split_time) {
                return Some(
                    row.split_time
                        .with_field_mut(|field| PendingSegmentCellCommit {
                            row_index: field.data.row_index,
                            kind: field.data.kind,
                            value,
                        }),
                );
            }

            if let Some(value) = take_segment_cell_pending_value(&row.segment_time) {
                return Some(
                    row.segment_time
                        .with_field_mut(|field| PendingSegmentCellCommit {
                            row_index: field.data.row_index,
                            kind: field.data.kind,
                            value,
                        }),
                );
            }

            if let Some(value) = take_segment_cell_pending_value(&row.best_segment_time) {
                return Some(row.best_segment_time.with_field_mut(|field| {
                    PendingSegmentCellCommit {
                        row_index: field.data.row_index,
                        kind: field.data.kind,
                        value,
                    }
                }));
            }

            for handle in &row.comparison_times {
                if let Some(value) = take_segment_cell_pending_value(handle) {
                    return Some(handle.with_field_mut(|field| PendingSegmentCellCommit {
                        row_index: field.data.row_index,
                        kind: field.data.kind,
                        value,
                    }));
                }
            }
        }

        None
    }
}
