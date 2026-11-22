//! Splits-editor glue shared by its feature modules.
//!
//! Pure value synchronization and drawing remain separate from feature workflows;
//! native selection is delegated to the dialog facility. Callers uphold the
//! editor's UI-thread ownership and provide localized dialog titles.

use crate::ui::windows::splits_editor_window::{
    metadata::MetadataFieldChrome,
    segments::{SegmentCellChrome, SegmentCellKind},
};
use livesplit_core::{
    Lang, TimeSpan,
    run::editor::{
        ParseError, RowState as RunEditorRow, SegmentState as RunEditorSegment, SelectionState,
        State as RunEditorState,
    },
    settings::{ImageCache, ImageId},
};
use livesplit_gui::{graphics::Image as RasterImage, widgets::TextInputHandle};

#[cfg(test)]
mod drawing_tests;

// These lightweight helpers serve multiple editor features. Workflow decisions
// stay with those features; shared synchronization and value operations live here.

pub fn set_metadata_input_suggestions(
    handle: &TextInputHandle<MetadataFieldChrome>,
    suggestions: Vec<String>,
) {
    handle.with_field_mut(|field| {
        *field.data.suggestions.borrow_mut() = suggestions;
    });
}

pub fn default_category_suggestions() -> Vec<String> {
    vec![
        String::from("Any%"),
        String::from("Low%"),
        String::from("100%"),
    ]
}

pub fn sync_text_input<T>(handle: &TextInputHandle<T>, text: &str) {
    if handle.text() == text {
        return;
    }

    handle.with_field_mut(|field| {
        field.input.set_text_and_reset_history(text.to_owned());
    });
}

pub fn sync_metadata_text_input(handle: &TextInputHandle<MetadataFieldChrome>, text: &str) {
    sync_text_input(handle, text);
    handle.with_field_mut(|field| {
        *field.data.stored_value.borrow_mut() = text.to_owned();
        field.data.invalid = false;
    });
}

pub fn sync_segment_cell_invalid_state(
    handle: &TextInputHandle<SegmentCellChrome>,
    lang: Lang,
) -> bool {
    handle.with_field_mut(|field| {
        let current_text = field.input.text();
        let next_invalid = current_text != field.data.stored_value.borrow().as_str()
            && !segment_cell_text_is_valid(field.data.kind, current_text, lang);
        let changed = field.data.invalid != next_invalid;
        field.data.invalid = next_invalid;
        changed
    })
}

pub fn segment_cell_text_is_valid(kind: SegmentCellKind, text: &str, lang: Lang) -> bool {
    match kind {
        SegmentCellKind::Name | SegmentCellKind::GroupName => true,
        SegmentCellKind::SplitTime
        | SegmentCellKind::SegmentTime
        | SegmentCellKind::BestSegmentTime
        | SegmentCellKind::ComparisonTime(_) => parse_segment_time(text, lang).is_ok(),
    }
}

/// Segment times can be cleared or zero. Ignore surrounding whitespace from
/// a paste in both validation and commit. Only the timer offset may be negative.
pub fn parse_segment_time(text: &str, lang: Lang) -> Result<Option<TimeSpan>, ParseError> {
    let time = TimeSpan::parse_opt_with_lang(text.trim(), lang)
        .map_err(|source| ParseError::ParseTime { source })?;
    if time.is_some_and(|time| time < TimeSpan::zero()) {
        Err(ParseError::NegativeTimeNotAllowed)
    } else {
        Ok(time)
    }
}

pub fn decode_cached_icon(image_cache: &ImageCache, image_id: &ImageId) -> Option<RasterImage> {
    let image = image_cache.lookup(image_id)?;

    if image.is_empty() {
        return None;
    }

    RasterImage::from_encoded(image.data())
}

pub fn active_segment_index(state: &RunEditorState) -> usize {
    state
        .segments()
        .find(|segment| matches!(segment.selected, SelectionState::Active))
        .map(|segment| segment.segment_index)
        .unwrap_or(0)
}

pub fn permanent_custom_variables(state: &RunEditorState) -> impl Iterator<Item = (&str, &str)> {
    state
        .metadata
        .custom_variables()
        .filter(|(_, variable)| variable.is_permanent)
        .map(|(name, variable)| (name, variable.value.as_str()))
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
