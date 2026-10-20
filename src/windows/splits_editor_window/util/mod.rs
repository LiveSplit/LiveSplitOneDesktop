//! Splits-editor glue shared by its feature modules.
//!
//! Pure value synchronization and drawing remain separate from feature workflows;
//! native selection is delegated to the dialog facility. Callers uphold the
//! editor's UI-thread ownership and provide localized dialog titles.

use crate::{
    localization::{Label, resolve},
    windows::splits_editor_window::{
        metadata::MetadataFieldChrome,
        segments::{SegmentCellChrome, SegmentCellKind},
    },
};
use livesplit_core::{
    Lang, TimeSpan,
    run::editor::{
        RowState as RunEditorRow, SegmentState as RunEditorSegment, SelectionState,
        State as RunEditorState,
    },
    settings::{ImageCache, ImageId},
};
use livesplit_gui::{
    skia_safe::{Data, Image as SkiaImage},
    widgets::TextInputHandle,
    winit::keyboard::{Key, NamedKey},
};
use rfd::FileDialog;
use std::fs;

#[cfg(test)]
mod drawing_tests;

// These lightweight helpers serve multiple editor features. Workflow decisions
// stay with those features; shared synchronization and value operations live here.

pub fn is_activation_key(key: Key<&str>) -> bool {
    // Winit reports Space as a character; keep it available for keyboard activation.
    matches!(key, Key::Named(NamedKey::Enter) | Key::Character(" "))
}

pub fn choose_icon_bytes(title: &str, lang: Lang) -> Option<Vec<u8>> {
    let path = FileDialog::new()
        .set_title(title)
        .add_filter(
            resolve(Label::Image, lang),
            &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico"],
        )
        .pick_file()?;
    fs::read(path).ok()
}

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

pub fn sync_segment_text_input(handle: &TextInputHandle<SegmentCellChrome>, text: &str) {
    sync_text_input(handle, text);
    handle.with_field_mut(|field| {
        *field.data.stored_value.borrow_mut() = text.to_owned();
        field.data.pending_value.borrow_mut().take();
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
        | SegmentCellKind::ComparisonTime(_) => TimeSpan::parse_opt_with_lang(text, lang)
            .is_ok_and(|time| time.is_none_or(|time| time >= TimeSpan::zero())),
    }
}

pub fn take_segment_cell_pending_value(
    handle: &TextInputHandle<SegmentCellChrome>,
) -> Option<String> {
    handle.with_field_mut(|field| field.data.pending_value.borrow_mut().take())
}

pub fn set_metadata_input_invalid(handle: &TextInputHandle<MetadataFieldChrome>, invalid: bool) {
    handle.with_field_mut(|field| {
        field.data.invalid = invalid;
    });
}

pub fn set_metadata_input_stored_value(handle: &TextInputHandle<MetadataFieldChrome>, text: &str) {
    handle.with_field_mut(|field| {
        *field.data.stored_value.borrow_mut() = text.to_owned();
    });
}

pub fn decode_cached_icon(image_cache: &ImageCache, image_id: &ImageId) -> Option<SkiaImage> {
    let image = image_cache.lookup(image_id)?;

    if image.is_empty() {
        return None;
    }

    SkiaImage::from_encoded(Data::new_copy(image.data()))
}

pub fn active_segment_index(state: &RunEditorState) -> usize {
    state
        .segments()
        .find(|segment| matches!(segment.selected, SelectionState::Active))
        .map(|segment| segment.segment_index)
        .unwrap_or(0)
}

pub fn permanent_custom_variables(state: &RunEditorState) -> Vec<(String, String)> {
    state
        .metadata
        .custom_variables()
        .filter(|(_, variable)| variable.is_permanent)
        .map(|(name, variable)| (name.to_owned(), variable.value.to_owned()))
        .collect()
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
