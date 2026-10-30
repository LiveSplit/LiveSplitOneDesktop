//! Caller configuration contract for the text-input widget's chrome and actions.
//!
//! Owns the existing style/label, blur, spin and suggestion hooks/default methods;
//! model ownership, event routing and rendering remain in the parent/widget impl.
//! Callers supply localized application text and keep the usual edit/undo
//! semantics when overriding hooks. No ambient defaults or services are introduced.

use crate::text_input::{
    TextInput, TextInputSpinButtons, TextInputSpinDirection, TextInputStyle, TextInputSuggestion,
};

/// Popup ordering supplied by the caller. This does not change prefix completion
/// or remove choices; a small categorical list can stay stable as text changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SuggestionOrder {
    /// Rank related choices against the entered text.
    #[default]
    Similarity,
    /// Case-insensitive alphabetical order, independent of the entered text.
    Alphabetical,
}

pub trait TextInputChrome {
    fn label(&self) -> &str;

    fn accessibility_label(&self) -> &str {
        self.label()
    }

    fn placeholder(&self) -> &str;

    /// Opt in with a localized action name. The GUI never supplies an English
    /// fallback, and callers can update this when previewing another language.
    fn secret_visibility_label(&self, _visible: bool) -> Option<&str> {
        None
    }

    fn style(&self, input: &TextInput) -> TextInputStyle;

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
