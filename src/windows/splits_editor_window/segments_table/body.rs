//! Segment/group row assembly and translation of table interaction positions.
//!
//! Generic table mechanics own pointer capture and keyboard focus. This module
//! supplies domain cells, maps positions to semantic identities, and retains the
//! existing selection/hover policy. Snapshot identities index caller-provided
//! UI-thread handles; construction never mutates the run or opens native windows.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::splits_editor_window::{
        action::SplitsEditorAction,
        segments::{EditorRowTarget, HoveredSegmentRowHandle, SelectedSegmentHandle},
        segments_table::{
            SEGMENT_TABLE_ROW_HEIGHT, SegmentRowControls, SegmentsTableData, SegmentsTableInputs,
            TableRowInputs, comparison_accessibility_label, row::SegmentsTableRowWidget,
        },
    },
};
use livesplit_gui::{
    theme::AppearanceHandle,
    widgets::{EditableTableBody, EditableTableRow, SlotHandle, TableBodyInteraction, Widget},
};
use std::rc::Rc;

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
        self.selected_segment.request_focus(self.row_indices[row]);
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
    segment_icon_menu: SegmentRowControls,
    language: LanguageHandle,
    appearance: AppearanceHandle,
) -> impl Widget<SplitsEditorAction> + use<> {
    let interaction = SegmentTableInteraction {
        language: language.clone(),
        row_indices: data.rows.iter().map(|row| row.target).collect(),
        hovered_row,
        selected_segment: selected_segment.clone(),
    };

    // Each heading is shared down its column. Remounting the table refreshes
    // names after a language change or a comparison rename or reorder without
    // replacing the retained text editors or touching their drafts.
    let lang = language.get();
    let columns: Vec<Rc<str>> = [
        Label::SegmentName,
        Label::SplitTime,
        Label::SegmentTime,
        Label::BestSegment,
    ]
    .into_iter()
    .map(|label| resolve(label, lang))
    .chain(
        data.comparison_names
            .iter()
            .map(|name| comparison_accessibility_label(name, lang)),
    )
    .map(Rc::from)
    .collect();
    let group_name: Rc<str> = resolve(Label::GroupName, lang).into();
    let rows = data.rows.iter().enumerate().map(|(row_index, row)| {
        let cells = match row.target {
            EditorRowTarget::Segment(index) => {
                let row = &inputs.segments[index];
                for (cell, label) in row.cells().zip(&columns) {
                    cell.with_field_mut(|field| field.data.column_heading = Some(label.clone()));
                }
                TableRowInputs::Segment(row.clone())
            }
            EditorRowTarget::Group(index) => {
                let name = &inputs.groups[index];
                name.with_field_mut(|field| field.data.column_heading = Some(group_name.clone()));
                TableRowInputs::Group(name.clone())
            }
        };
        let (row_widget, cells) = SegmentsTableRowWidget::new(
            row.clone(),
            row_index,
            selected_segment.clone(),
            cells,
            segment_icon_menu.clone(),
            language.clone(),
            appearance.clone(),
        );

        EditableTableRow::new(SlotHandle::new(row_widget), cells)
            .expect("every segment/group row has at least its name cell")
    });
    EditableTableBody::new(SEGMENT_TABLE_ROW_HEIGHT, rows, interaction)
}
