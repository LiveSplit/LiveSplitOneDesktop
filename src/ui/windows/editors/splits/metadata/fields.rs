//! Retained metadata field values and suggestions. Callers update the model and displayed field together on the UI thread.
use crate::ui::{
    editor_controls::sync_text_input, windows::editors::splits::metadata::MetadataFieldChrome,
};
use livesplit_gui::widgets::TextInputHandle;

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

pub fn sync_metadata_text_input(handle: &TextInputHandle<MetadataFieldChrome>, text: &str) {
    sync_text_input(handle, text);
    handle.with_field_mut(|field| {
        *field.data.stored_value.borrow_mut() = text.to_owned();
        field.data.invalid = false;
    });
}
