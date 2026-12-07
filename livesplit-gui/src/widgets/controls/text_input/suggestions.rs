//! Private suggestion operations on the parent widget's existing UI-thread state.
//!
//! Owns inline-preview eligibility/dismissal, filtering, acceptance and popup
//! open/close helpers. The Widget impl chooses when to call them; caller chrome
//! supplies suggestions and editing semantics. Keep RefCell borrows, undo behavior,
//! popup requests and redraw results in their current order. Suggestion state stays
//! within the parent widget's UI-thread model.

use crate::{
    Window, diagnostics,
    text::{
        boundaries::next_grapheme_boundary,
        editing::bindings as edit_bindings,
        editor::{
            EditCommand, Movement, TextInputField, TextInputSuggestion,
            native::completion_movement,
            suggestions::{inline_completion, order_suggestions},
        },
        words::{Words, platform_policy::POLICY},
    },
    widgets::{
        Event, PopupMenuActionMap, PopupMenuEntry,
        controls::text_input::{
            DismissedInlineSuggestion, SuggestionPopup, TextInput, TextInputChrome,
            suggestion_request::SuggestionRequest,
        },
    },
};
use std::time::Instant;

/// Secret and multiline editors keep their own roles even if their caller
/// has supplied a completion source.
pub(crate) fn field_suggestion_popup<T: TextInputChrome>(
    field: &TextInputField<T>,
) -> Option<SuggestionPopup> {
    if field.input.is_secret() || field.input.is_multiline() {
        return None;
    }
    field.data.suggestion_popup(&field.input)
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

        self.open_suggestion_menu_with_selection(window, true)
    }

    /// Keyboard and accessibility opening share one requested owner frame. Key
    /// events have no native owner handle; the frame supplies that borrow without
    /// retaining a window or depending on hover-help configuration.
    pub(crate) fn handle_suggestion_command(&mut self, command: EditCommand) -> bool {
        if command == EditCommand::Cancel && self.pending_suggestions.take().is_some() {
            return true;
        }

        if !edit_bindings::popup::opens_suggestions(command)
            || self.controller.focused_field().is_none()
        {
            return false;
        }

        self.queue_suggestions()
    }

    /// Key and accessibility events lack the borrowed window needed to open a
    /// popup. Coalesce them until the owner frame can capture the current list.
    pub(crate) fn queue_suggestions(&mut self) -> bool {
        let available = self.model.with_field_mut(|field| {
            !field.input.has_active_preedit()
                && field_suggestion_popup(field).is_some_and(SuggestionPopup::has_items)
        });

        if !available || self.suggestion_popup.expanded() {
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
                || input.has_active_preedit()
                || input.display_caret() != Some(input.text().len())
            {
                return None;
            }

            let current = input.text();
            let suggestions = field.data.suggestions(input)?;
            let (suggestion, prefix_end) =
                inline_completion(current, suggestions, |suggestion| &suggestion.value)?;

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

            order_suggestions(
                &mut suggestions,
                field.input.text(),
                field.data.suggestion_order(),
                |item| &item.value,
            );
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
        let Some(movement) = completion_movement(command) else {
            return false;
        };

        // This also excludes selection, IME composition, secrets and multiline
        // fields. In particular an End from the middle first navigates through
        // entered text; only another End can accept the remaining preview.
        let Some((suggestion, start)) = self.current_inline_suggestion() else {
            return false;
        };
        let changed = self.model.with_field_mut(|field| {
            let end = match movement {
                Movement::Right => next_grapheme_boundary(&suggestion.value, start),
                Movement::WordRight => Words::new(&suggestion.value).next(start, POLICY),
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

    pub(crate) fn open_suggestion_menu(&mut self, window: &Window) -> bool {
        self.open_suggestion_menu_with_selection(window, false)
    }

    pub(crate) fn open_suggestion_menu_with_selection(
        &mut self,
        window: &Window,
        keyboard: bool,
    ) -> bool {
        let suggestions = self.filtered_suggestions();

        if suggestions.is_empty() {
            return self.close_suggestion_menu();
        }

        if matches!(
            SuggestionPopup::from_items(&suggestions),
            SuggestionPopup::List { .. }
        ) {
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
            return self.suggestion_popup.open(self.rect, |source, commands| {
                commands
                    .request_suggestions_open(source, window.id(), request)
                    .inspect_err(|error| {
                        diagnostics::report(format_args!(
                            "Failed to request suggestion list: {error}"
                        ))
                    })
                    .is_ok()
            });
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

        self.suggestion_popup.open(self.rect, |source, commands| {
            self.suggestion_menu.open_below(
                window,
                source,
                self.rect,
                f64::from(self.rect.width()),
                keyboard,
                commands,
            )
        })
    }

    pub(crate) fn close_suggestion_menu(&mut self) -> bool {
        let pending = self.pending_suggestions.take().is_some();
        self.suggestion_popup.close() || pending
    }
}

#[cfg(test)]
mod tests {
    //! Fuzzy ranking and semantic navigation without windows or a clipboard.

    use crate::{
        ClickSettings, FontContext, PopupCommandQueue, Window,
        appearance::theme::{Appearance, FONT_SIZE_TEXT_BOX},
        graphics::{Rect, surfaces, text::FontMgr},
        interaction::events::{ElementState, MouseButton},
        popup::{PopupCommand, PopupOpen},
        text::{
            editor::{
                KillBuffer, SuggestionOrder, TextInput as Model, TextInputCaption, TextInputStyle,
                controller_without_clipboard, test_layout,
            },
            words::platform_policy::POLICY,
        },
        widgets::{Event, TextInputHandle, Widget, controls::text_input::suggestions::*},
    };

    struct Chrome {
        suggestions: &'static [&'static str],
        order: SuggestionOrder,
    }

    impl TextInputChrome for Chrome {
        fn caption(&self) -> TextInputCaption<'_> {
            TextInputCaption::Label("fixture.suggestion")
        }

        fn suggestion_order(&self) -> SuggestionOrder {
            self.order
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
    fn editable_combo_keeps_its_draft_and_role_as_suggestions_appear() {
        use crate::{
            AccessibilityBuilder,
            accesskit::{Action, ActionData, ActionRequest, AutoComplete, HasPopup, Role, TreeId},
        };

        let (mut input, handle) = widget("typed", &[]);
        let combo = |input: &TextInput<Chrome>| {
            let mut builder = AccessibilityBuilder::new("", input.rect);
            let mut nodes = Vec::new();
            Widget::<()>::append_accessibility(input, &mut builder, &mut Vec::new(), &mut nodes);
            builder
                .finish(nodes)
                .into_parts()
                .0
                .nodes
                .into_iter()
                .find(|(_, node)| node.role() == Role::EditableComboBox)
                .unwrap()
        };
        let (id, empty) = combo(&input);
        assert_eq!(empty.auto_complete(), Some(AutoComplete::Both));
        assert_eq!(empty.has_popup(), Some(HasPopup::Listbox));
        assert!(empty.supports_action(Action::SetValue));
        assert!(!empty.supports_action(Action::Expand));
        let act = |input: &mut TextInput<Chrome>, action, data| {
            Widget::<()>::handle_accessibility_action(
                input,
                &[],
                &ActionRequest {
                    action,
                    data,
                    target_tree: TreeId::ROOT,
                    target_node: id,
                },
            )
            .needs_redraw
        };
        assert!(!act(&mut input, Action::Expand, None));
        handle.with_field_mut(|field| field.data.suggestions = &["first", "second"]);
        assert!(combo(&input).1.supports_action(Action::Expand));
        assert!(act(&mut input, Action::Expand, None));
        assert_eq!(combo(&input).1.is_expanded(), Some(false));
        assert!(act(&mut input, Action::Collapse, None));
        assert!(input.pending_suggestions.is_none());
        let visible = input
            .suggestion_popup
            .source
            .visible(&Default::default())
            .unwrap();
        assert_eq!(combo(&input).1.is_expanded(), Some(true));
        assert_eq!(handle.text(), "typed");
        drop(visible);
        assert_eq!(combo(&input).1.is_expanded(), Some(false));
        assert!(act(
            &mut input,
            Action::SetValue,
            Some(ActionData::Value("custom".into()))
        ));
        assert_eq!(handle.text(), "custom");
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
    fn suggestion_button_opens_on_release_without_moving_the_caret() {
        let queue = PopupCommandQueue::new();
        let handle = TextInputHandle::new(
            Chrome {
                suggestions: &["The Legend of Zelda"],
                order: SuggestionOrder::Similarity,
            },
            "The".into(),
            false,
        );
        let mut input = TextInput::with_controller(
            handle.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );
        let fonts = FontContext::new(FontMgr::new());
        let bounds = Rect::from_wh(600.0, 48.0);
        let mut surface = surfaces::raster_n32_premul((600, 48)).unwrap();
        Widget::<()>::layout(&mut input, &fonts, bounds).unwrap();
        Widget::<()>::focus_first(&mut input);
        handle.with_field_mut(|field| field.input.set_caret(1, false));
        Widget::<()>::draw(&mut input, surface.canvas(), &fonts, false).unwrap();

        let arrow = input.pointer_layouts()[0]
            .suggestion_button_rect()
            .expect("the suggestion opener is painted")
            .center();
        let window = Window::for_popup_test();
        let button = |state, position| Event::MouseInput {
            state,
            button: MouseButton::Left,
            position: Some(position),
            window: &window,
            click_settings: ClickSettings::SINGLE,
        };

        for release in [bounds.center(), arrow] {
            Widget::<()>::handle_event(&mut input, button(ElementState::Pressed, arrow));
            assert!(
                queue.drain().is_empty(),
                "holding the indicator keeps it closed"
            );
            Widget::<()>::handle_event(&mut input, button(ElementState::Released, release));
            let commands = queue.drain();
            if release == arrow {
                assert!(matches!(
                    commands.as_slice(),
                    [PopupCommand::Open {
                        popup: PopupOpen::Suggestions { .. }
                    }]
                ));
            } else {
                assert!(commands.is_empty(), "release away cancels the opening");
            }
            assert_eq!(handle.with_field_mut(|field| field.input.caret()), 1);
        }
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
            // Compositions reach the model only with the portable engine.
            #[cfg(not(native_text))]
            Composition,
            Unfocused,
        }

        for excluded in [
            Excluded::NoChoices,
            Excluded::Multiline,
            Excluded::Secret,
            #[cfg(not(native_text))]
            Excluded::Composition,
            Excluded::Unfocused,
        ] {
            let (mut input, handle) = widget("the", &["The Legend of Zelda"]);
            handle.with_field_mut(|field| match excluded {
                Excluded::NoChoices => field.data.suggestions = &[],
                Excluded::Multiline => field.input = Model::new("the".into(), true),
                Excluded::Secret => field.input.set_secret(true),
                #[cfg(not(native_text))]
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
        use crate::interaction::events::{
            ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey,
        };

        let (mut input, handle) = widget("the", &["The Legend of Zelda"]);

        let down = KeyEvent {
            physical_key: PhysicalKey::Unidentified,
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
        // Words follow the platform: Windows accepts the following space too.
        let legend = if POLICY.skip_spaces_forward {
            "The Legend "
        } else {
            "The Legend"
        };
        let (mut input, handle) = widget("The", &["The Legend of Zelda: Ocarina of Time"]);
        navigate(&mut input, Movement::Right, false);
        assert_eq!(handle.text(), "The ");
        navigate(&mut input, Movement::WordRight, false);
        assert_eq!(handle.text(), legend);
        // Undo history belongs to the portable engine's model.
        #[cfg(not(native_text))]
        handle.with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "The ");
            assert!(field.input.redo());
        });
        navigate(&mut input, Movement::LineEnd, false);
        assert_eq!(handle.text(), "The Legend of Zelda: Ocarina of Time");
        #[cfg(not(native_text))]
        handle.with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), legend);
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
                "The Legend",
            ),
            (
                "no ma",
                &["No Major Glitches"][..],
                SuggestionOrder::Alphabetical,
                "No Maj",
                "No Major",
            ),
        ] {
            // Windows accepts the space after the word as well.
            let word = if POLICY.skip_spaces_forward {
                format!("{word} ")
            } else {
                word.to_owned()
            };

            for (command, expected) in [
                (movement(Movement::Right), character),
                (movement(Movement::WordRight), &*word),
                (movement(Movement::LineEnd), choices[0]),
                (movement(Movement::DocumentEnd), choices[0]),
                (movement(Movement::ParagraphEnd), choices[0]),
                (movement(Movement::ParagraphForward), choices[0]),
                (movement(Movement::ParagraphDown), choices[0]),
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

                    // Undo history belongs to the portable engine's model.
                    #[cfg(not(native_text))]
                    {
                        assert!(field.input.undo());
                        assert_eq!(field.input.text(), prefix);
                        assert_eq!(field.input.display_caret(), Some(prefix.len()));
                        assert!(!field.input.has_selection());
                        assert!(!field.input.can_undo());

                        assert!(field.input.redo());
                        assert_eq!(field.input.text(), expected);
                    }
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

    // A native editor moves its own caret before the end.
    #[cfg(not(native_text))]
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
        // Compositions reach the model only with the portable engine.
        #[cfg(not(native_text))]
        {
            handle.with_field_mut(|field| field.input.set_preedit("字".into(), Some((0, 3))));
            navigate(&mut input, Movement::LineEnd, false);
            assert_eq!(handle.text(), "Game 👨‍👩‍👧‍👦 e\u{301}");
            handle.with_field_mut(|field| field.input.clear_preedit());
        }
        handle.with_field_mut(|field| field.input.set_selection(0, field.input.text().len()));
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
