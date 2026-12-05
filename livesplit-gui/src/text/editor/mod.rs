//! Text editing, layout, painting and caller-configured UI input contracts.
//!
//! Native window lifecycle belongs to the runtime, and application localization
//! supplies menu text explicitly. Controllers and shared label handles stay on
//! the UI thread; callers preserve field focus and secret-input export policies.

pub(crate) mod accessibility;
pub(crate) mod body;
// The portable engine owns composition decoration; native editors draw their own mark.
#[cfg(not(native_text))]
pub(crate) mod composition;
mod controller;
pub mod editing;
mod field;
mod layout;
pub(crate) mod native;
pub(crate) mod render;
pub(crate) mod suggestions;

pub use crate::text::editing::commands::{
    Boundary, Deletion, EditCommand, KillBuffer, Movement, ScrollTarget,
};
pub use crate::text::editor::controller::context_menu_labels::TextInputContextMenuLabelsHandle;
#[cfg(test)]
pub(crate) use crate::text::editor::controller::context_menu_labels::test_context_menu_labels;
pub use crate::text::editor::layout::paragraph::measure_text_input_height;
#[cfg(test)]
pub(crate) use controller::fixtures::{controller_without_clipboard, layout as test_layout};
pub use controller::{FieldPointer, TextInputContextMenuLabels, TextInputController};
// Both menu styles use the focused field's standard actions and availability.
// Keep the public context-menu names for callers.
pub use editing::{
    Action as TextInputContextMenuAction, Availability as TextInputContextMenuState,
};
pub use field::normalize_paste_text;
pub use field::{
    NumberSpacing, SelectionAppearance, TextInput, TextInputCaption, TextInputCaret,
    TextInputColors, TextInputContent, TextInputField, TextInputProps, TextInputSingleLineAlign,
    TextInputSpinButtons, TextInputSpinDirection, TextInputStatus, TextInputStatusMark,
    TextInputStyle, TextInputSuggestion,
};
#[cfg(not(native_text))]
pub(crate) use layout::RangeLayout;
#[cfg(not(native_text))]
pub use layout::TextInputHit;
pub use layout::TextInputLayout;
#[cfg(not(native_text))]
pub(crate) use layout::VerticalDirection;
pub(crate) use layout::geometry::CaptionStatus;
pub use render::draw_text_input;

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
