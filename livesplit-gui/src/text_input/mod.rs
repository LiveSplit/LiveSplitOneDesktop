//! Text editing, layout, painting and caller-configured UI input contracts.
//!
//! Native window lifecycle belongs to the runtime, and application localization
//! supplies menu text explicitly. Controllers and shared label handles stay on
//! the UI thread; callers preserve field focus and secret-input export policies.

mod command;
mod context_menu_labels;
mod controller;
pub mod editing;
mod field;
mod geometry;
mod layout;
mod paragraph;
mod render;
mod text;

pub use command::{Boundary, Deletion, EditCommand, KillBuffer, Movement, ScrollTarget};
pub use context_menu_labels::TextInputContextMenuLabelsHandle;
#[cfg(test)]
pub(crate) use context_menu_labels::test_context_menu_labels;
#[cfg(test)]
pub(crate) use controller::tests::{controller_without_clipboard, layout as test_layout};
pub use controller::{
    TextInputContextMenuAction, TextInputContextMenuLabels, TextInputContextMenuState,
    TextInputController,
};
pub use field::{
    SelectionAppearance, TextInput, TextInputColors, TextInputField, TextInputProps,
    TextInputSingleLineAlign, TextInputSpinButtons, TextInputSpinDirection, TextInputStyle,
    TextInputSuggestion,
};
pub(crate) use geometry::caret_rect_for_display;
pub use layout::{TextInputHit, TextInputLayout};
pub use paragraph::measure_text_input_height;
pub use render::draw_text_input;
pub use text::normalize_paste_text;
pub(crate) use text::{
    next_grapheme_boundary, next_word_boundary, previous_grapheme_boundary, previous_word_boundary,
    utf8_to_utf16, utf16_to_utf8,
};
