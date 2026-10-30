//! Private suggestion operations on the parent widget's existing UI-thread state.
//!
//! Owns inline-preview eligibility/dismissal, filtering, acceptance and popup
//! open/close helpers. The Widget impl chooses when to call them; caller chrome
//! supplies suggestions and editing semantics. Keep RefCell borrows, undo behavior,
//! popup requests and redraw results in their current order. Suggestion state stays
//! within the parent widget's UI-thread model.

use crate::{
    diagnostics,
    platform::input::popup,
    popup_runtime::SuggestionRequest,
    text_input::{
        EditCommand, Movement, TextInputSuggestion, next_grapheme_boundary, next_word_boundary,
    },
    widgets::{
        Event, PopupMenuActionMap, PopupMenuEntry, open_popup_menu,
        text_input::{DismissedInlineSuggestion, SuggestionOrder, TextInput, TextInputChrome},
    },
};
use livesplit_core::run::editor::FuzzyList;
use skia_safe::Point;
use std::{collections::HashMap, time::Instant};
use winit::window::Window;

/// Match a normalized prefix while retaining an offset in the original choice.
/// Lowercasing can change UTF-8 length (K → k) or expand one scalar (İ → i̇),
/// so the input's byte length cannot be used to slice the suggested spelling.
/// A prefix ending inside an expansion has no valid original boundary.
fn completion_prefix_end(value: &str, lower_prefix: &str) -> Option<usize> {
    // Game/category titles are commonly ASCII. Compare their borrowed bytes
    // without allocating a lowercase copy on every unchanged paint.
    if value.is_ascii() && lower_prefix.is_ascii() {
        return value
            .get(..lower_prefix.len())
            .filter(|prefix| prefix.eq_ignore_ascii_case(lower_prefix))
            .map(|_| lower_prefix.len());
    }

    let lower = value.to_lowercase();

    if lower == lower_prefix {
        return Some(value.len());
    }

    if !lower.starts_with(lower_prefix) {
        return None;
    }

    let mut normalized_length = 0;

    for (index, character) in value.char_indices() {
        normalized_length += character.to_lowercase().map(char::len_utf8).sum::<usize>();

        if normalized_length == lower_prefix.len() {
            return Some(index + character.len_utf8());
        }

        if normalized_length > lower_prefix.len() {
            return None;
        }
    }

    None
}

impl<T> TextInput<T>
where
    T: TextInputChrome,
{
    pub(crate) fn open_pending_suggestions(&mut self, event: &Event<'_>) -> bool {
        let Event::Frame { window, .. } = event else {
            return false;
        };

        if self.pending_suggestions.take().is_none() {
            return false;
        }

        self.open_suggestion_menu_with_selection(*window, true)
    }

    /// Keyboard and accessibility opening share one requested owner frame. Key
    /// events have no native owner handle; the frame supplies that borrow without
    /// retaining a window or depending on hover-help configuration.
    pub(crate) fn handle_suggestion_command(&mut self, command: EditCommand) -> bool {
        if command == EditCommand::Cancel && self.pending_suggestions.take().is_some() {
            return true;
        }

        if !popup::opens_suggestions(command) || self.controller.focused_field().is_none() {
            return false;
        }

        let available = self.model.with_field_mut(|field| {
            !field.input.is_secret()
                && !field.input.is_multiline()
                && field.input.preedit().is_none()
                && field
                    .data
                    .suggestions(&field.input)
                    .is_some_and(|suggestions| !suggestions.is_empty())
        });

        if !available {
            return false;
        }

        self.pending_suggestions.get_or_insert_with(Instant::now);
        true
    }

    // The offset is a character boundary in the returned suggestion, which can
    // differ from the entered prefix's byte length after case normalization.
    fn current_inline_suggestion(&self) -> Option<(TextInputSuggestion, usize)> {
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
            let suggestions = field.data.suggestions(input)?;
            let mut best: Option<(TextInputSuggestion, usize, usize)> = None;

            // An exact choice anywhere suppresses the preview. Match and rank in
            // one pass: lowercase each Unicode candidate once, and count its
            // characters once instead of repeating work in every comparison.
            for suggestion in suggestions {
                let Some(prefix_end) = completion_prefix_end(&suggestion.value, &current_lower)
                else {
                    continue;
                };

                if prefix_end == suggestion.value.len() {
                    return None;
                }

                let length = suggestion.value.chars().count();

                if best.as_ref().is_none_or(|(current, _, current_length)| {
                    (length, suggestion.value.as_str()) < (*current_length, current.value.as_str())
                }) {
                    best = Some((suggestion, prefix_end, length));
                }
            }

            let (suggestion, prefix_end, _) = best?;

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

            Some((suggestion, prefix_end))
        })
    }

    pub(crate) fn inline_suggestion_preview(&self) -> Option<String> {
        self.current_inline_suggestion()
            .and_then(|(suggestion, prefix_end)| {
                suggestion.value.get(prefix_end..).map(str::to_owned)
            })
    }

    pub(crate) fn dismiss_current_inline_suggestion(&mut self) -> bool {
        let Some((suggestion, _)) = self.current_inline_suggestion() else {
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

            let mut suggestions = field.data.suggestions(&field.input).unwrap_or_default();

            if field.data.suggestion_order() == SuggestionOrder::Alphabetical {
                // Prepare lowercased keys once per explicit popup open. Retain
                // equal-key order, every choice and its original label/tooltip;
                // neither typed text nor the selected value influences this list.
                suggestions.sort_by_cached_key(|suggestion| suggestion.value.to_lowercase());
                return suggestions;
            }

            let current = field.input.text();

            if current.is_empty() {
                return suggestions;
            }

            // Large catalogues are bounded by their source; small lists retain
            // every choice. Ranking and this index exist only for an explicit
            // popup open, outside drawing and unchanged input frames.
            let mut fuzzy = FuzzyList::new();

            for suggestion in &suggestions {
                fuzzy.push(&suggestion.value);
            }

            let ordered = fuzzy.search_similar(current, suggestions.len());
            let ranks = ordered
                .iter()
                .enumerate()
                .map(|(index, &name)| (name, index))
                .collect::<HashMap<_, _>>();
            suggestions.sort_by_key(|suggestion| {
                ranks
                    .get(suggestion.value.as_str())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
            suggestions
        })
    }

    pub(crate) fn autocomplete_current_input(&mut self) -> bool {
        let Some(suggestion) = self
            .current_inline_suggestion()
            .map(|(suggestion, _)| suggestion.value)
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

    /// Forward navigation can enter the preview only from the real text's end.
    /// Reusing ordinary editing boundaries keeps Unicode characters and words
    /// identical to normal caret movement, regardless of the OS key binding.
    pub(crate) fn accept_suggestion_navigation(&mut self, command: EditCommand) -> bool {
        let EditCommand::Move {
            movement,
            extend: false,
        } = command
        else {
            return false;
        };

        if !matches!(
            movement,
            Movement::Right
                | Movement::WordRight
                | Movement::LineEnd
                | Movement::DocumentEnd
                | Movement::ParagraphEnd
                | Movement::ParagraphForward
        ) {
            return false;
        }

        // This also excludes selection, IME composition, secrets and multiline
        // fields. In particular an End from the middle first navigates through
        // entered text; only another End can accept the remaining preview.
        let Some((suggestion, start)) = self.current_inline_suggestion() else {
            return false;
        };
        let changed = self.model.with_field_mut(|field| {
            let end = match movement {
                Movement::Right => next_grapheme_boundary(&suggestion.value, start),
                Movement::WordRight => next_word_boundary(&suggestion.value, start),
                _ => suggestion.value.len(),
            };

            let Some(accepted) = suggestion.value.get(..end).filter(|_| end > start) else {
                return false;
            };
            // Accept the suggested spelling of the prefix along with the new
            // chunk. Case normalization can change its UTF-8 length, so use the
            // suggestion's boundary for both the text and the final caret. One
            // undo restores the original spelling and caret together.
            field.input.replace_text(accepted);
            true
        });

        if changed {
            self.sync_dismissed_inline_suggestion();
            self.close_suggestion_menu();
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

        if suggestions
            .iter()
            .all(|suggestion| suggestion.tooltip.is_none())
        {
            // Plain completion lists share the font dropdown's capped viewport,
            // scrollbar, wrapped rows and keyboard reveal. Descriptive entries
            // retain the existing menu path so caller-provided help is preserved.
            let mut actions = PopupMenuActionMap::new();
            let items = suggestions
                .into_iter()
                .map(|suggestion| {
                    actions.insert(suggestion.value.clone());
                    suggestion.value
                })
                .collect();
            self.suggestion_actions = actions;
            let request =
                SuggestionRequest::capture(window, items, keyboard.then_some(0), self.rect);
            let opened = match self.popups.request_suggestions_open(
                self.suggestion_menu_source_id.clone(),
                window.id(),
                request,
            ) {
                Ok(()) => true,
                Err(error) => {
                    diagnostics::report(format_args!("Failed to request suggestion list: {error}"));
                    false
                }
            };

            self.suggestion_popup_visible = opened;
            return opened;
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
        self.pending_suggestions = None;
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

#[cfg(test)]
mod tests {
    //! Fuzzy ranking and semantic navigation without windows or a clipboard.

    use super::*;

    use crate::{
        FontContext, PopupCommandQueue,
        text_input::{
            KillBuffer, TextInput as Model, TextInputStyle, controller_without_clipboard,
            test_layout,
        },
        theme::{Appearance, FONT_SIZE_TEXT_BOX},
        widgets::{Event, TextInputHandle, Widget},
    };

    use skia_safe::{FontMgr, Rect};

    struct Chrome {
        suggestions: &'static [&'static str],
        order: SuggestionOrder,
    }

    impl TextInputChrome for Chrome {
        fn suggestion_order(&self) -> SuggestionOrder {
            self.order
        }

        fn label(&self) -> &str {
            "fixture.suggestion"
        }

        fn placeholder(&self) -> &str {
            ""
        }

        fn style(&self, _: &Model) -> TextInputStyle {
            Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX)
        }

        fn suggestions(&self, _: &Model) -> Option<Vec<TextInputSuggestion>> {
            Some(
                self.suggestions
                    .iter()
                    .copied()
                    .map(|value| TextInputSuggestion {
                        value: value.into(),
                        tooltip: None,
                    })
                    .collect(),
            )
        }
    }

    #[test]
    fn fuzzy_menus_rank_exact_matches_first_for_games_and_categories() {
        let (mut input, handle) = widget("sm", &["Super Mario", "sm", "Any%", "Nothing"]);

        assert_eq!(
            input
                .filtered_suggestions()
                .iter()
                .map(|suggestion| suggestion.value.as_str())
                .collect::<Vec<_>>(),
            ["sm", "Super Mario", "Any%", "Nothing"]
        );

        Widget::<()>::focus_first(&mut input);
        assert!(input.inline_suggestion_preview().is_none());
        handle.with_field_mut(|field| field.input.set_text_and_reset_history("ay".into()));
        assert_eq!(input.filtered_suggestions()[0].value, "Any%");
        assert!(input.inline_suggestion_preview().is_none());
        handle.with_field_mut(|field| field.input.set_text_and_reset_history("Su".into()));

        assert_eq!(
            input.inline_suggestion_preview().as_deref(),
            Some("per Mario")
        );
    }

    #[test]
    fn complete_titles_have_no_inline_suffix_and_shorter_prefixes_win() {
        let (input, _) = widget(
            "The Legend of Zelda",
            &[
                "The Legend of Zelda: Unfamiliar Fan Adventure",
                "The Legend of Zelda: Ocarina of Time",
                "The Legend of Zelda",
            ],
        );

        assert!(input.inline_suggestion_preview().is_none());

        let (input, _) = widget(
            "The Legend of Zel",
            &[
                "The Legend of Zelda: Unfamiliar Fan Adventure",
                "The Legend of Zelda: Ocarina of Time",
                "The Legend of Zelda",
            ],
        );

        assert_eq!(input.inline_suggestion_preview().as_deref(), Some("da"));
    }

    #[test]
    fn category_menus_include_all_choices_even_when_the_current_value_is_complete() {
        const CATEGORIES: &[&str] = &[
            "Any%",
            "100%",
            "Low%",
            "No Major Glitches",
            "All Dungeons",
            "All Bosses",
            "All Items",
            "All Hearts",
            "All Masks",
            "All Quests",
            "All Shrines",
            "Master Quest",
            "Glitchless",
            "Restricted",
            "Unrestricted",
            "Legacy",
            "Alternative",
            "Challenge",
        ];
        let (input, _) = widget("Any%", CATEGORIES);
        let choices = input.filtered_suggestions();
        assert_eq!(choices.len(), CATEGORIES.len());
        assert_eq!(choices[0].value, "Any%");

        for category in CATEGORIES {
            assert!(choices.iter().any(|choice| choice.value == *category));
        }
    }

    #[test]
    fn alphabetical_menus_keep_all_choices_in_the_same_order_as_text_changes() {
        const CHOICES: &[&str] = &["Low%", "any%", "All Bosses", "100%", "Any%"];
        let (input, handle) = widget("", CHOICES);
        handle.with_field_mut(|field| field.data.order = SuggestionOrder::Alphabetical);

        for query in ["", "Any%", "Low%", "All", "not a category", " "] {
            handle.with_field_mut(|field| field.input.set_text_and_reset_history(query.into()));
            let choices = input.filtered_suggestions();
            let labels = choices
                .iter()
                .map(|choice| choice.value.as_str())
                .collect::<Vec<_>>();

            // Case-insensitive ties preserve their supplied order, and choosing
            // another category must not move it to the front of the whole menu.
            assert_eq!(
                labels,
                ["100%", "All Bosses", "any%", "Any%", "Low%"],
                "{query}"
            );
        }
    }

    #[track_caller]
    fn widget(
        text: &str,
        suggestions: &'static [&'static str],
    ) -> (TextInput<Chrome>, TextInputHandle<Chrome>) {
        let handle = TextInputHandle::new(
            Chrome {
                suggestions,
                order: SuggestionOrder::Similarity,
            },
            text.into(),
            false,
        );

        let mut input = TextInput::with_controller(
            handle.clone(),
            &PopupCommandQueue::new().producer(),
            controller_without_clipboard(),
        );

        let fonts = FontContext::new(FontMgr::new());
        Widget::<()>::layout(&mut input, &fonts, Rect::from_xywh(0.0, 0.0, 600.0, 48.0)).unwrap();
        Widget::<()>::focus_first(&mut input);
        handle.with_field_mut(|field| field.input.set_caret(text.len(), false));
        input
            .layouts
            .push(handle.with_field_mut(|field| test_layout(&mut field.input)));
        (input, handle)
    }

    #[track_caller]
    fn navigate(input: &mut TextInput<Chrome>, movement: Movement, extend: bool) {
        Widget::<()>::handle_event(
            input,
            Event::Edit {
                command: EditCommand::Move { movement, extend },
                repeat: false,
                kill_buffer: &KillBuffer::default(),
                viewport: None,
            },
        );
    }

    #[test]
    fn down_opens_suggestions_once_without_changing_text_and_escape_or_blur_cancels() {
        for order in [SuggestionOrder::Similarity, SuggestionOrder::Alphabetical] {
            for movement in [Movement::Down, Movement::DownOrEnd] {
                let (mut input, handle) = widget("the", &["The Legend of Zelda"]);
                handle.with_field_mut(|field| field.data.order = order);
                navigate(&mut input, movement, false);
                let deadline = input.pending_suggestions.unwrap();

                assert_eq!(handle.text(), "the");
                assert_eq!(Widget::<()>::frame_request(&input).deadline, Some(deadline));
                assert!(!Widget::<()>::frame_request(&input).animation);
                navigate(&mut input, movement, false);
                assert_eq!(input.pending_suggestions, Some(deadline));

                assert!(input.handle_suggestion_command(EditCommand::Cancel));
                assert!(input.pending_suggestions.is_none());
                assert_eq!(Widget::<()>::frame_request(&input), Default::default());
                assert_eq!(handle.text(), "the");

                navigate(&mut input, movement, false);
                assert!(input.pending_suggestions.is_some());
                Widget::<()>::clear_focus(&mut input);
                assert!(input.pending_suggestions.is_none());
                assert_eq!(Widget::<()>::frame_request(&input), Default::default());
            }
        }
    }

    #[test]
    fn ordinary_multiline_secret_and_composing_inputs_keep_their_down_key() {
        #[derive(Debug)]
        enum Excluded {
            NoChoices,
            Multiline,
            Secret,
            Composition,
            Unfocused,
        }

        for excluded in [
            Excluded::NoChoices,
            Excluded::Multiline,
            Excluded::Secret,
            Excluded::Composition,
            Excluded::Unfocused,
        ] {
            let (mut input, handle) = widget("the", &["The Legend of Zelda"]);
            handle.with_field_mut(|field| match excluded {
                Excluded::NoChoices => field.data.suggestions = &[],
                Excluded::Multiline => field.input = Model::new("the".into(), true),
                Excluded::Secret => field.input.set_secret(true),
                Excluded::Composition => field.input.set_preedit("字".into(), Some((0, 3))),
                Excluded::Unfocused => {}
            });

            if matches!(excluded, Excluded::Unfocused) {
                Widget::<()>::clear_focus(&mut input);
            }

            let command = EditCommand::Move {
                movement: Movement::Down,
                extend: false,
            };

            assert!(!input.handle_suggestion_command(command), "{excluded:?}");
            assert!(input.pending_suggestions.is_none());
        }
    }

    #[test]
    fn raw_down_schedules_the_combo_and_native_deactivation_cancels_only_its_opening() {
        use winit::{
            event::{ElementState, KeyEvent},
            keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey},
        };

        let (mut input, handle) = widget("the", &["The Legend of Zelda"]);

        let down = KeyEvent {
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            logical_key: Key::Named(NamedKey::ArrowDown),
            key_without_modifiers: Key::Named(NamedKey::ArrowDown),
            text: None,
            text_with_all_modifiers: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
        };

        let update = Widget::<()>::handle_event(&mut input, Event::KeyboardInput(&down));
        assert!(update.needs_redraw);
        assert!(input.pending_suggestions.is_some());
        assert_eq!(handle.text(), "the");

        Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
        assert!(input.pending_suggestions.is_none());
        assert!(Widget::<()>::has_focus(&input));
        assert_eq!(Widget::<()>::frame_request(&input), Default::default());
    }

    #[test]
    fn forward_navigation_accepts_characters_words_and_end_as_undoable_chunks() {
        let (mut input, handle) = widget("The", &["The Legend of Zelda: Ocarina of Time"]);
        navigate(&mut input, Movement::Right, false);
        assert_eq!(handle.text(), "The ");
        navigate(&mut input, Movement::WordRight, false);
        assert_eq!(handle.text(), "The Legend ");
        handle.with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "The ");
            assert!(field.input.redo());
        });
        navigate(&mut input, Movement::LineEnd, false);
        assert_eq!(handle.text(), "The Legend of Zelda: Ocarina of Time");
        handle.with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "The Legend ");
        });
    }

    #[test]
    fn every_completion_acceptance_corrects_prefix_case_in_one_undoable_edit() {
        let movement = |movement| EditCommand::Move {
            movement,
            extend: false,
        };

        for (prefix, choices, order, character, word) in [
            (
                "the leg",
                &["The Legend of Zelda"][..],
                SuggestionOrder::Similarity,
                "The Lege",
                "The Legend ",
            ),
            (
                "no ma",
                &["No Major Glitches"][..],
                SuggestionOrder::Alphabetical,
                "No Maj",
                "No Major ",
            ),
        ] {
            for (command, expected) in [
                (movement(Movement::Right), character),
                (movement(Movement::WordRight), word),
                (movement(Movement::LineEnd), choices[0]),
                (movement(Movement::DocumentEnd), choices[0]),
                (movement(Movement::ParagraphEnd), choices[0]),
                (movement(Movement::ParagraphForward), choices[0]),
                (EditCommand::NextField { backwards: false }, choices[0]),
            ] {
                let (mut input, handle) = widget(prefix, choices);
                handle.with_field_mut(|field| field.data.order = order);
                assert!(input.inline_suggestion_preview().is_some());
                assert_eq!(handle.text(), prefix);

                Widget::<()>::handle_event(
                    &mut input,
                    Event::Edit {
                        command,
                        repeat: false,
                        kill_buffer: &KillBuffer::default(),
                        viewport: None,
                    },
                );

                assert_eq!(handle.text(), expected, "{command:?}");
                handle.with_field_mut(|field| {
                    assert_eq!(field.input.display_caret(), Some(expected.len()));
                    assert!(!field.input.has_selection());

                    assert!(field.input.undo());
                    assert_eq!(field.input.text(), prefix);
                    assert_eq!(field.input.display_caret(), Some(prefix.len()));
                    assert!(!field.input.has_selection());
                    assert!(!field.input.can_undo());

                    assert!(field.input.redo());
                    assert_eq!(field.input.text(), expected);
                });
            }
        }
    }

    #[test]
    fn repeated_partial_acceptance_preserves_the_remaining_game_and_category_preview() {
        const GAME: &str = "The Legend of Zelda: Ocarina of Time";
        const CATEGORY: &str = "No Major Glitches";

        for (prefix, choices, order) in [
            ("The", &[GAME][..], SuggestionOrder::Similarity),
            ("No", &[CATEGORY][..], SuggestionOrder::Alphabetical),
        ] {
            let (mut input, handle) = widget(prefix, choices);
            handle.with_field_mut(|field| field.data.order = order);
            let completion = choices[0];

            // Each accepted character changes the real input. Reusing the last
            // candidates must immediately show the shorter suffix, even before
            // a source can publish replacement suggestions for that new input.
            for _ in 0..4 {
                navigate(&mut input, Movement::Right, false);
                let entered = handle.text();
                let preview = input.inline_suggestion_preview().unwrap();

                assert_eq!(preview, completion.strip_prefix(entered.as_str()).unwrap());
                assert_eq!(format!("{entered}{preview}"), completion);
            }

            // Retained candidates do not advertise a completion for unrelated
            // edits, and an explicitly completed title needs no ghost suffix.
            for text in ["unrelated", "", completion] {
                handle.with_field_mut(|field| {
                    field.input.set_text_and_reset_history(text.into());
                    field.input.set_caret(text.len(), false);
                });

                assert!(input.inline_suggestion_preview().is_none());
            }
        }
    }

    #[test]
    fn end_from_the_middle_navigates_before_accepting_and_shift_only_selects() {
        let (mut input, handle) = widget("the", &["The Legend of Zelda"]);
        handle.with_field_mut(|field| field.input.set_caret(0, false));
        navigate(&mut input, Movement::LineEnd, false);
        assert_eq!(handle.text(), "the");

        assert_eq!(
            handle.with_field_mut(|field| field.input.display_caret()),
            Some(3)
        );

        navigate(&mut input, Movement::Right, true);
        assert_eq!(handle.text(), "the");
        navigate(&mut input, Movement::LineEnd, false);
        assert_eq!(handle.text(), "The Legend of Zelda");
    }

    #[test]
    fn character_acceptance_preserves_graphemes_and_composition() {
        let (mut input, handle) = widget("game ", &["Game 👨‍👩‍👧‍👦 e\u{301}dition"]);
        navigate(&mut input, Movement::Right, false);
        assert_eq!(handle.text(), "Game 👨‍👩‍👧‍👦");
        navigate(&mut input, Movement::Right, false);
        navigate(&mut input, Movement::Right, false);
        assert_eq!(handle.text(), "Game 👨‍👩‍👧‍👦 e\u{301}");
        handle.with_field_mut(|field| field.input.set_preedit("字".into(), Some((0, 3))));
        navigate(&mut input, Movement::LineEnd, false);
        assert_eq!(handle.text(), "Game 👨‍👩‍👧‍👦 e\u{301}");
        handle.with_field_mut(|field| {
            field.input.clear_preedit();
            field.input.set_selection(0, field.input.text().len());
        });
        navigate(&mut input, Movement::LineEnd, false);
        assert_eq!(handle.text(), "Game 👨‍👩‍👧‍👦 e\u{301}");
    }

    #[test]
    fn case_normalization_keeps_preview_and_acceptance_on_original_boundaries() {
        for (entered, choices, preview, first_character) in [
            ("i\u{307}", &["İstanbul"][..], "stanbul", "İs"),
            ("k", &["Kart"][..], "art", "Ka"),
            ("K", &["kart"][..], "art", "ka"),
        ] {
            let (mut input, handle) = widget(entered, choices);
            assert_eq!(input.inline_suggestion_preview().as_deref(), Some(preview));
            navigate(&mut input, Movement::Right, false);
            assert_eq!(handle.text(), first_character);
            navigate(&mut input, Movement::LineEnd, false);
            assert_eq!(handle.text(), choices[0]);
            assert!(input.inline_suggestion_preview().is_none());
        }

        // The typed i is only part of İ's lowercase expansion. There is no
        // original scalar boundary to enter until the whole expansion matches.
        let (mut input, handle) = widget("i", &["İstanbul"]);
        assert!(input.inline_suggestion_preview().is_none());
        navigate(&mut input, Movement::Right, false);
        assert_eq!(handle.text(), "i");
    }
}
