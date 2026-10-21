//! Refreshes system caret width in the editor's retained field chrome.
//!
//! Preference observation and publication belong to the application/runtime.
//! This runs only at explicit chrome invalidation, including inactive tabs, and
//! must not reset editing state or replace the fields' captured color styles.

use crate::windows::splits_editor_window::{
    SplitsEditorWindow, auto_splitter::AutoSplitterSettingBinding,
};
use std::iter;

impl SplitsEditorWindow {
    /// Update every retained input, including models whose tab is not mounted.
    /// Call after publishing the owner's resolved appearance on the UI thread.
    pub fn refresh_input_caret_width(&mut self) {
        let width = self.appearance.get().caret_width().logical_pixels();

        // These models outlive reconstructed widgets. Refresh just the system
        // metric in place, without reinitializing selection, preedit or history.
        for handle in [
            &self.metadata.game_name,
            &self.metadata.category_name,
            &self.metadata.offset,
            &self.metadata.attempts,
        ] {
            handle.with_field_mut(|field| field.data.style.caret_width = width);
        }

        for handle in self
            .segments
            .segment_rows
            .iter()
            .flat_map(|row| {
                [
                    &row.name,
                    &row.split_time,
                    &row.segment_time,
                    &row.best_segment_time,
                ]
                .into_iter()
                .chain(&row.comparison_times)
            })
            .chain(&self.segments.group_names)
        {
            handle.with_field_mut(|field| field.data.style.caret_width = width);
        }

        for row in &self.variables.variable_rows {
            row.value
                .with_field_mut(|field| field.data.style.caret_width = width);
        }

        for handle in self
            .auto_splitter
            .auto_splitter_settings
            .bindings
            .iter()
            .filter_map(|binding| match binding {
                AutoSplitterSettingBinding::TextInput { handle, .. }
                | AutoSplitterSettingBinding::FileSelect { handle, .. } => Some(handle),
                _ => None,
            })
            .chain(iter::once(&self.auto_splitter.auto_splitter_path))
        {
            handle.with_field_mut(|field| field.data.style.caret_width = width);
        }
    }
}
