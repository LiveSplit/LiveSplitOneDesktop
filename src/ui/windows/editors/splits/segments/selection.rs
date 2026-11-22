//! Project grouped rows onto canonical segment indices. Group headers carry no editable segment state.
use livesplit_core::run::editor::{
    RowState as RunEditorRow, SegmentState as RunEditorSegment, SelectionState,
    State as RunEditorState,
};

pub fn active_segment_index(state: &RunEditorState) -> usize {
    state
        .segments()
        .find(|segment| matches!(segment.selected, SelectionState::Active))
        .map(|segment| segment.segment_index)
        .unwrap_or(0)
}

// Input buffers are indexed by canonical segment identity while the visible
// table includes group headers. Filter without cloning strings or allocating a
// second state, keeping frequent editor synchronization cheap.
pub trait RunEditorStateExt {
    fn segments(&self) -> impl Iterator<Item = &RunEditorSegment>;
}

impl RunEditorStateExt for RunEditorState {
    fn segments(&self) -> impl Iterator<Item = &RunEditorSegment> {
        self.rows.iter().filter_map(|row| match row {
            RunEditorRow::Segment(segment) => Some(segment),
            RunEditorRow::SegmentGroup(_) => None,
        })
    }
}
