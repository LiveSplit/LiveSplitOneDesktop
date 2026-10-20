//! Private suggestion operations on the parent widget's existing UI-thread state.
//!
//! Owns inline-preview eligibility/dismissal, filtering, acceptance and popup
//! open/close helpers. The Widget impl chooses when to call them; caller chrome
//! supplies suggestions and editing semantics. Keep RefCell borrows, undo behavior,
//! popup requests and redraw results in their current order. Suggestion state stays
//! within the parent widget's UI-thread model.

use crate::{
    diagnostics,
    text_input::TextInputSuggestion,
    widgets::{
        PopupMenuActionMap, PopupMenuEntry, open_popup_menu,
        text_input::{DismissedInlineSuggestion, TextInput, TextInputChrome},
    },
};
use skia_safe::Point;
use winit::window::Window;

impl<T> TextInput<T>
where
    T: TextInputChrome,
{
    fn current_inline_suggestion(&self) -> Option<TextInputSuggestion> {
        self.controller.focused_field()?;

        self.model.with_field_mut(|field| {
            let input = &field.input;

            // The inline preview is only trustworthy when the user is typing at
            // the end of the field with no selection or IME composition. In any
            // other state it is easy to render a suffix that suggests the wrong
            // edit, so we suppress it instead of guessing.
            if input.is_secret()
                || input.is_multiline()
                || input.text().is_empty()
                || input.has_selection()
                || input.preedit().is_some()
                || input.display_caret() != Some(input.text().len())
            {
                return None;
            }

            let current = input.text();
            let current_lower = current.to_lowercase();
            let suggestion = field
                .data
                .suggestions(input)?
                .into_iter()
                .find(|suggestion| {
                    suggestion.value.len() > current.len()
                        && suggestion.value.to_lowercase().starts_with(&current_lower)
                })?;

            if self
                .dismissed_inline_suggestion
                .as_ref()
                .is_some_and(|dismissed| {
                    dismissed.input_text == current
                        && dismissed.suggestion_value == suggestion.value
                })
            {
                return None;
            }

            Some(suggestion)
        })
    }

    pub(crate) fn inline_suggestion_preview(&self) -> Option<String> {
        self.current_inline_suggestion().and_then(|suggestion| {
            let current = self.model.text();

            suggestion
                .value
                .get(current.len()..)
                .filter(|remainder| !remainder.is_empty())
                .map(str::to_owned)
        })
    }

    pub(crate) fn dismiss_current_inline_suggestion(&mut self) -> bool {
        let Some(suggestion) = self.current_inline_suggestion() else {
            return false;
        };

        let dismissed = DismissedInlineSuggestion {
            input_text: self.model.text(),
            suggestion_value: suggestion.value,
        };

        if self.dismissed_inline_suggestion.as_ref() == Some(&dismissed) {
            return false;
        }

        // Escape should only silence the exact preview the user just rejected.
        // As soon as the typed text changes, we allow suggestions to appear
        // again instead of carrying a stale dismissal forward.
        self.dismissed_inline_suggestion = Some(dismissed);
        true
    }

    pub(crate) fn sync_dismissed_inline_suggestion(&mut self) {
        let current_text = self.model.text();

        if self
            .dismissed_inline_suggestion
            .as_ref()
            .is_some_and(|dismissed| dismissed.input_text != current_text)
        {
            self.dismissed_inline_suggestion = None;
        }
    }

    fn filtered_suggestions(&self) -> Vec<TextInputSuggestion> {
        self.model.with_field_mut(|field| {
            if field.input.is_secret() {
                return Vec::new();
            }

            let suggestions = field.data.suggestions(&field.input).unwrap_or_default();
            let current = field.input.text();

            if current.is_empty() {
                return suggestions;
            }

            let current_lower = current.to_lowercase();
            suggestions
                .into_iter()
                .filter(|suggestion| suggestion.value.to_lowercase().starts_with(&current_lower))
                .collect()
        })
    }

    pub(crate) fn autocomplete_current_input(&mut self) -> bool {
        let Some(suggestion) = self
            .current_inline_suggestion()
            .map(|suggestion| suggestion.value)
        else {
            return false;
        };

        let changed = self
            .model
            .with_field_mut(|field| field.data.apply_suggestion(&mut field.input, &suggestion));

        if changed {
            self.dismissed_inline_suggestion = None;
        }

        changed
    }

    pub(crate) fn apply_suggestion_action(&mut self, action: usize) -> bool {
        let popup_changed = self.close_suggestion_menu();

        let Some(suggestion) = self.suggestion_actions.get(action) else {
            return popup_changed;
        };

        let changed = self
            .model
            .with_field_mut(|field| field.data.apply_suggestion(&mut field.input, suggestion));
        changed || popup_changed
    }

    pub(crate) fn open_suggestion_menu(&mut self, window: &dyn Window) -> bool {
        self.open_suggestion_menu_with_selection(window, false)
    }

    pub(crate) fn open_suggestion_menu_with_selection(
        &mut self,
        window: &dyn Window,
        keyboard: bool,
    ) -> bool {
        let suggestions = self.filtered_suggestions();

        if suggestions.is_empty() {
            return self.close_suggestion_menu();
        }

        // Text and its action each own one string for the actual open request.
        // Capturing the action here avoids re-filtering against a later draft.
        let mut actions = PopupMenuActionMap::new();
        let entries = suggestions.into_iter().map(|suggestion| {
            let id = actions.insert(suggestion.value.clone());
            let entry = PopupMenuEntry::action(id, suggestion.value);

            if let Some(tooltip) = suggestion.tooltip {
                entry.with_tooltip(tooltip)
            } else {
                entry
            }
        });
        // Entries are configured before opening; no existing popup needs invalidation.
        let _ = self
            .suggestion_menu
            .set_entries(entries.collect::<Vec<_>>());
        self.suggestion_actions = actions;

        let opened = if keyboard {
            self.suggestion_menu.open_from_keyboard(
                window,
                self.suggestion_menu_source_id.clone(),
                Point::new(self.rect.left, self.rect.bottom),
                self.rect.width() as f64,
                &self.popups,
            )
        } else {
            open_popup_menu(
                window,
                self.suggestion_menu_source_id.clone(),
                self.suggestion_menu.clone(),
                Point::new(self.rect.left, self.rect.bottom),
                self.rect.width() as f64,
                &self.popups,
            )
        };
        self.suggestion_popup_visible = opened;
        opened
    }

    pub(crate) fn close_suggestion_menu(&mut self) -> bool {
        let changed = self.suggestion_popup_visible;

        if changed {
            if let Err(error) = self
                .popups
                .request_popup_close(&self.suggestion_menu_source_id)
            {
                diagnostics::report(format_args!(
                    "Failed to request suggestion menu close: {error}"
                ));
            }

            self.suggestion_popup_visible = false;
        }
        changed
    }
}
