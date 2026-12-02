//! Caller configuration contract for the text-input widget's chrome and actions.
//!
//! Owns the existing style/label, blur, spin and suggestion hooks/default methods;
//! model ownership, event routing and rendering remain in the parent/widget impl.
//! Callers supply localized application text and keep the usual edit/undo
//! semantics when overriding hooks. No ambient defaults or services are introduced.

pub(crate) mod actions;
pub(crate) mod trailing_button;

use crate::text::editor::{
    SuggestionOrder, TextInput, TextInputCaption, TextInputSpinButtons, TextInputSpinDirection,
    TextInputStatus, TextInputStyle, TextInputSuggestion,
};

/// What a field can open. An empty list keeps its editable combo role
/// while an asynchronous source is loading or has returned no matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionPopup {
    List {
        has_items: bool,
    },
    /// Descriptive completions use menu entries to preserve their hover help.
    Menu,
}

impl SuggestionPopup {
    pub(crate) fn from_items(items: &[TextInputSuggestion]) -> Self {
        if items.iter().any(|item| item.tooltip.is_some()) {
            Self::Menu
        } else {
            Self::List {
                has_items: !items.is_empty(),
            }
        }
    }

    pub(crate) fn has_items(self) -> bool {
        !matches!(self, Self::List { has_items: false })
    }
}

pub trait TextInputChrome: 'static {
    /// Text drawn inside the field. An external label can name it separately
    /// through `accessibility_label` without taking up an extra line.
    fn caption(&self) -> TextInputCaption<'_> {
        TextInputCaption::None
    }

    fn accessibility_label(&self) -> &str {
        self.caption().label().unwrap_or_default()
    }

    /// Localized correction for the current invalid draft. Read the same
    /// validation result used for painting; this query must not edit or parse.
    fn validation_error(&self) -> Option<&str> {
        None
    }

    /// Some editors bind selection and deferred commits to the focused field.
    /// For those fields, moving the caret or replacing the value through
    /// accessibility must enter the same editing session as typing.
    fn focus_on_accessible_edit(&self) -> bool {
        false
    }

    /// Opt in with a localized action name. The GUI never supplies an English
    /// fallback, and callers can update this when previewing another language.
    fn secret_visibility_label(&self, _visible: bool) -> Option<&str> {
        None
    }

    fn style(&self, input: &TextInput) -> TextInputStyle;

    /// Up and Down move between cells when this field is part of a grid.
    #[doc(hidden)]
    fn vertical_navigation(&self) -> bool {
        false
    }

    fn on_blur(&mut self, _input: &mut TextInput) -> bool {
        false
    }

    fn spin_buttons(&self, _input: &TextInput) -> Option<TextInputSpinButtons> {
        None
    }

    fn apply_spin(&self, _input: &mut TextInput, _direction: TextInputSpinDirection) -> bool {
        false
    }

    fn suggestions(&self, _input: &TextInput) -> Option<Vec<TextInputSuggestion>> {
        None
    }

    /// Describe the popup without changing the draft. A retained catalogue
    /// should override this query so paint and accessibility can inspect it
    /// without copying its options. Only the open request needs a snapshot.
    fn suggestion_popup(&self, input: &TextInput) -> Option<SuggestionPopup> {
        let items = self.suggestions(input)?;
        Some(SuggestionPopup::from_items(&items))
    }

    /// Background work shown in the caption or suggestion slot. Only plain
    /// single-line fields show it: multiline fields have no slot for it, and
    /// a secret field's visibility button and a numeric field's spin buttons
    /// take the same edge, so it is not shown there rather than drawn over
    /// them. It is read on every frame, so it must not allocate.
    fn status(&self, _input: &TextInput) -> Option<TextInputStatus<'_>> {
        None
    }

    /// Retry the work behind a failed status, when the user activates its
    /// sign. The caller starts the work and replaces the status; returning
    /// whether the field itself changed.
    fn retry_status(&mut self, _input: &mut TextInput) -> bool {
        false
    }

    /// Popup ordering only; inline prefix completion keeps its existing policy.
    fn suggestion_order(&self) -> SuggestionOrder {
        SuggestionOrder::Similarity
    }

    fn apply_suggestion(&mut self, input: &mut TextInput, suggestion: &str) -> bool {
        if input.text() == suggestion {
            return false;
        }

        // Accepting a suggestion should behave like an ordinary edit so the
        // user can still undo back to the text they had typed before the
        // completion was applied.
        input.replace_text(suggestion);
        true
    }
}
