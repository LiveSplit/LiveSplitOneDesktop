//! Segment/group row assembly and translation of table interaction positions.
//!
//! Generic table mechanics own pointer capture and keyboard focus. This module
//! supplies domain cells, maps positions to semantic identities, and retains the
//! existing selection/hover policy. Snapshot identities index caller-provided
//! UI-thread handles; construction never mutates the run or opens native windows.

use crate::{
    localization::LanguageHandle,
    windows::splits_editor_window::{
        action::SplitsEditorAction,
        segments::{EditorRowTarget, HoveredSegmentRowHandle, SelectedSegmentHandle},
        segments_table::{
            SEGMENT_TABLE_ROW_HEIGHT, SegmentIconMenuHandles, SegmentsTableData,
            SegmentsTableInputs, TableRowInputs, row::SegmentsTableRowWidget,
        },
    },
};
use livesplit_gui::{
    theme::AppearanceHandle,
    widgets::{
        EditableTableBody, EditableTableRow, TableBodyInteraction, Widget, WidgetSlotHandle,
    },
};

struct SegmentTableInteraction {
    language: LanguageHandle,
    row_indices: Vec<EditorRowTarget>,
    hovered_row: HoveredSegmentRowHandle,
    selected_segment: SelectedSegmentHandle,
}

impl TableBodyInteraction<SplitsEditorAction> for SegmentTableInteraction {
    fn hovered_row_changed(&self, row: Option<usize>) {
        self.hovered_row.set(row.map(|row| self.row_indices[row]));
    }

    fn row_focused(&self, row: usize) {
        match self.row_indices[row] {
            EditorRowTarget::Segment(index) => self.selected_segment.set_active_only(index),
            EditorRowTarget::Group(index) => self.selected_segment.request_group_focus(index),
        }
    }

    fn select_row(&self, row: usize) -> SplitsEditorAction {
        self.row_indices[row].select().with_language(&self.language)
    }
}

pub fn build(
    data: &SegmentsTableData,
    inputs: SegmentsTableInputs<'_>,
    hovered_row: HoveredSegmentRowHandle,
    selected_segment: SelectedSegmentHandle,
    segment_icon_menu: SegmentIconMenuHandles,
    language: LanguageHandle,
    appearance: AppearanceHandle,
) -> impl Widget<SplitsEditorAction> + use<> {
    let interaction = SegmentTableInteraction {
        language: language.clone(),
        row_indices: data.rows.iter().map(|row| row.target).collect(),
        hovered_row,
        selected_segment: selected_segment.clone(),
    };

    let rows = data.rows.iter().enumerate().map(|(row_index, row)| {
        let (row_widget, cells) = SegmentsTableRowWidget::new(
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
        EditableTableRow::new(WidgetSlotHandle::new(row_widget), cells)
            .expect("every segment/group row has at least its name cell")
    });
    EditableTableBody::new(SEGMENT_TABLE_ROW_HEIGHT, rows, interaction)
}
