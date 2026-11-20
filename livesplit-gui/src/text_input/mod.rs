//! Text editing, layout, painting and caller-configured UI input contracts.
//!
//! Native window lifecycle belongs to the runtime, and application localization
//! supplies menu text explicitly. Controllers and shared label handles stay on
//! the UI thread; callers preserve field focus and secret-input export policies.

// Only the portable engine deletes text itself; native editors decide Backspace.
#[cfg(not(native_text))]
mod backspace;
pub(crate) mod body;
mod command;
mod context_menu_labels;
mod controller;
pub mod editing;
mod field;
mod geometry;
mod layout;
pub(crate) mod native;
mod paragraph;
pub(crate) mod render;
mod text;

pub use command::{Boundary, Deletion, EditCommand, KillBuffer, Movement, ScrollTarget};
pub use context_menu_labels::TextInputContextMenuLabelsHandle;
#[cfg(test)]
pub(crate) use context_menu_labels::test_context_menu_labels;
#[cfg(test)]
pub(crate) use controller::fixtures::{controller_without_clipboard, layout as test_layout};
pub use controller::{
    TextInputContextMenuAction, TextInputContextMenuLabels, TextInputContextMenuState,
    TextInputController,
};
pub use field::{
    NumberSpacing, SelectionAppearance, TextInput, TextInputCaret, TextInputColors,
    TextInputContent, TextInputField, TextInputProps, TextInputSingleLineAlign,
    TextInputSpinButtons, TextInputSpinDirection, TextInputStatus, TextInputStatusMark,
    TextInputStyle, TextInputSuggestion,
};
pub(crate) use geometry::{
    CaretPosition, WrapSpace, caret_rect_for_display, line_at, line_edge, word_drag_offset,
};
#[cfg(not(native_text))]
pub use layout::TextInputHit;
pub use layout::TextInputLayout;
pub use paragraph::measure_text_input_height;
pub use render::draw_text_input;
pub use text::normalize_paste_text;
pub(crate) use text::{
    graphemes, hit_offsets, inline_completion, next_grapheme_boundary, order_suggestions,
    previous_grapheme_boundary, utf8_to_utf16, utf16_to_utf8,
};

/// Whether the platform's own text system edits every text box (see
/// `controller`). The fields then validate their Edit menu, interpret keys and
/// apply edits natively, so text edits never arrive as edit commands; only
/// focus traversal and suggestion navigation do.
pub const NATIVE_EDITING: bool = cfg!(native_text);

/// Orders the suggestion list independently of inline prefix completion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SuggestionOrder {
    /// Rank related choices against the entered text.
    #[default]
    Similarity,
    /// Keep a case-insensitive alphabetical order as the draft changes.
    Alphabetical,
}
