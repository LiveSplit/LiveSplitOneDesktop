//! Text-prompt body, retained editing state and submit/cancel responses.
//!
//! The shared dialog shell owns window definition, presentation, focus and input
//! routing. Callers supply localized text and live language/appearance readers;
//! validation and application effects remain outside this retained body.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    window_commands::TextPromptCommand,
    windows::{
        TextPromptDialogConfig, TextPromptSubmit,
        dialog_buttons::confirmation_row,
        dialog_shell::{
            ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction, DialogWindow,
            InitialFocus,
        },
    },
};
use livesplit_gui::{
    WindowKey,
    dpi::LogicalSize,
    text_input::{TextInput as TextInputModel, TextInputContent, TextInputStyle},
    theme::{Appearance, AppearanceHandle, FONT_SIZE_TEXT_BOX},
    widgets::{
        Align, Button, ButtonData, Column, DialogScaffold, Flexible, HorizontalAlign, Spacer,
        TextBlock, TextInput, TextInputChrome, TextInputHandle, Update, VerticalAlign,
    },
};
use std::borrow::Cow;

pub type TextPromptDialogWindow = DialogWindow<TextPromptContent>;

pub struct TextPromptContent {
    title: String,
    submit: TextPromptSubmit,
    input: TextInputHandle<TextPromptFieldChrome>,
    description: String,
    confirm_label: String,
    language: LanguageHandle,
    popups: livesplit_gui::PopupCommandProducer,
}

// Logical client bounds give the prompt's input and footer their intended size.
const GEOMETRY: DialogGeometry = DialogGeometry {
    initial: LogicalSize::new(420.0, 200.0),
    minimum: LogicalSize::new(380.0, 180.0),
};

impl TextPromptDialogWindow {
    pub fn new(
        key: WindowKey,
        owner: WindowKey,
        config: TextPromptDialogConfig,
        language: LanguageHandle,
        appearance: AppearanceHandle,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        let input = TextInputHandle::new(
            TextPromptFieldChrome {
                label: config.label,
                placeholder: config.placeholder,
                content: content(&config.submit),
                appearance: appearance.clone(),
            },
            config.default_value,
            false,
        );

        Self::with_content(
            key,
            owner,
            GEOMETRY,
            DialogInteraction {
                focus: InitialFocus::First,
                activation: ActivationPolicy::Guarded,
            },
            TextPromptContent {
                title: config.title,
                submit: config.submit,
                input,
                description: config.description,
                confirm_label: config.confirm_label,
                language,
                popups: popups.clone(),
            },
            appearance,
        )
    }
}

impl TextPromptContent {
    fn submit_command(&self, key: WindowKey) -> TextPromptCommand {
        TextPromptCommand::Submit {
            dialog: key,
            submit: self.submit.clone(),
            text: self.input.text(),
        }
    }
}

impl DialogContent for TextPromptContent {
    type Action = TextPromptDialogAction;
    type Command = TextPromptCommand;

    fn build_root(&self, appearance: Appearance) -> DialogScaffold<TextPromptDialogAction> {
        text_prompt_dialog_root(
            self.description.clone(),
            self.confirm_label.clone(),
            self.input.clone(),
            self.language.clone(),
            appearance,
            &self.popups,
        )
    }

    fn title(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.title)
    }

    fn default_command(&self, key: WindowKey) -> Option<TextPromptCommand> {
        Some(self.submit_command(key))
    }

    fn cancel_command(&self, key: WindowKey) -> Option<TextPromptCommand> {
        Some(TextPromptCommand::Close(key))
    }

    fn activate(
        &self,
        key: WindowKey,
        action: TextPromptDialogAction,
    ) -> Update<TextPromptCommand> {
        Update::redraw_with(match action {
            TextPromptDialogAction::Confirm(_) => self.submit_command(key),
            TextPromptDialogAction::Cancel(_) => TextPromptCommand::Close(key),
        })
    }
}

/// What the field of a prompt holds: a time for the goal of a generated
/// comparison, which then sits at the end of the field with equally wide
/// digits like every other time field, and a name otherwise. Exhaustive, so a
/// new prompt has to choose.
fn content(submit: &TextPromptSubmit) -> TextInputContent {
    match submit {
        TextPromptSubmit::GenerateGoal => TextInputContent::Number,
        TextPromptSubmit::Add
        | TextPromptSubmit::AddVariable
        | TextPromptSubmit::Import { .. }
        | TextPromptSubmit::Copy
        | TextPromptSubmit::RenameComparison { .. } => TextInputContent::Text,
    }
}

#[derive(Clone)]
struct TextPromptFieldChrome {
    label: String,
    placeholder: String,
    content: TextInputContent,
    // The model retains the kind of input while its colors and system caret
    // width follow the owning dialog on each style query.
    appearance: AppearanceHandle,
}

impl TextInputChrome for TextPromptFieldChrome {
    fn label(&self) -> &str {
        &self.label
    }

    fn placeholder(&self) -> &str {
        &self.placeholder
    }

    fn style(&self, _input: &TextInputModel) -> TextInputStyle {
        let mut style = self.appearance.get().text_input_style(FONT_SIZE_TEXT_BOX);
        style.content = self.content;
        style
    }
}

#[derive(Clone)]
pub enum TextPromptDialogAction {
    Confirm(String),
    // Keep the caller's confirm text and editing state intact while the built-in
    // Cancel label follows the application's live preference.
    Cancel(LanguageHandle),
}

impl ButtonData for TextPromptDialogAction {
    fn label(&self) -> &str {
        match self {
            Self::Confirm(label) => label.as_str(),
            Self::Cancel(language) => resolve(Label::Cancel, language.get()),
        }
    }
}

fn text_prompt_dialog_root(
    description: String,
    confirm_label: String,
    input: TextInputHandle<TextPromptFieldChrome>,
    language: LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> DialogScaffold<TextPromptDialogAction> {
    DialogScaffold::new(
        Column::new()
            .spacing(12.0)
            .push(TextBlock::new(description, appearance.muted_text_style()))
            .push(TextInput::retained(input, popups))
            .push(Flexible::new(Spacer::new(0.0)).grow(1.0).min_height(0.0)),
        Align::new(confirmation_row(
            Button::with_style(
                TextPromptDialogAction::Confirm(confirm_label),
                appearance.dialog_button_style(),
            ),
            Button::with_style(
                TextPromptDialogAction::Cancel(language),
                appearance.dialog_button_style(),
            ),
        ))
        .horizontal(HorizontalAlign::End)
        .vertical(VerticalAlign::Center),
        appearance.dialog_scroll_style(),
        appearance.dialog_footer_style(),
    )
}

#[cfg(test)]
mod tests {
    //! Input-state coverage without native windows, clipboard or global preferences.
    //! The injected publisher supplies resolved languages; editing invariants stay
    //! with the existing input model rather than a rebuilt prompt tree.

    use crate::{
        localization::{LiveLanguage, SUPPORTED_LANGUAGES},
        windows::{FIRST_DIALOG_WINDOW_KEY_RAW, MAIN_WINDOW_KEY, text_prompt_dialog_window::*},
    };

    use livesplit_core::Lang;

    use livesplit_gui::{
        PopupCommandQueue,
        theme::{CaretWidth, LiveAppearance},
    };

    #[test]
    fn only_the_goal_time_prompt_holds_a_number() {
        for (submit, expected) in [
            (TextPromptSubmit::GenerateGoal, TextInputContent::Number),
            (TextPromptSubmit::AddVariable, TextInputContent::Text),
            (
                TextPromptSubmit::RenameComparison {
                    old_name: "fixture".into(),
                },
                TextInputContent::Text,
            ),
        ] {
            let prompt = TextPromptDialogWindow::new(
                WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW),
                MAIN_WINDOW_KEY,
                TextPromptDialogConfig {
                    title: String::new(),
                    description: String::new(),
                    label: String::new(),
                    placeholder: String::new(),
                    default_value: "1:23:45.67".into(),
                    confirm_label: "fixture.confirm".into(),
                    submit,
                },
                LiveLanguage::new(Lang::English).reader(),
                LiveAppearance::new(Appearance::Dark).reader(),
                &PopupCommandQueue::new().producer(),
            );

            prompt.content().input.with_field_mut(|field| {
                assert_eq!(field.data.style(&field.input).content, expected);
            });
        }
    }

    #[test]
    fn live_cancel_updates_preserve_input_selection_and_undo_history() {
        let mut language = LiveLanguage::new(Lang::English);
        let mut appearance = LiveAppearance::new(Appearance::Dark);

        let prompt = TextPromptDialogWindow::new(
            WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW),
            MAIN_WINDOW_KEY,
            TextPromptDialogConfig {
                title: String::new(),
                description: String::new(),
                label: String::new(),
                placeholder: String::new(),
                default_value: "original".into(),
                confirm_label: "fixture.confirm".into(),
                submit: TextPromptSubmit::AddVariable,
            },
            language.reader(),
            appearance.reader(),
            &PopupCommandQueue::new().producer(),
        );

        prompt.content().input.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text("edited");
            field.input.set_selection(1, 4);
        });

        for (index, &lang) in SUPPORTED_LANGUAGES.iter().enumerate() {
            language.set(lang);
            let width = if index % 2 == 0 {
                CaretWidth::new(8).unwrap()
            } else {
                CaretWidth::DEFAULT
            };
            appearance.set(Appearance::Dark.with_caret_width(width));
            prompt.content().input.with_field_mut(|field| {
                // Compositions reach the model only with the portable editing engine;
                // macOS composes in the native view (`livesplit_gui::text_input::NATIVE_EDITING`).
                #[cfg(not(target_os = "macos"))]
                field.input.set_preedit("한".into(), Some((0, 0)));

                assert_eq!(
                    field.data.style(&field.input).caret_width,
                    width.logical_pixels()
                );

                assert_eq!(
                    field.input.has_active_preedit(),
                    cfg!(not(target_os = "macos"))
                );
                assert_eq!(field.input.text(), "edited");
                assert_eq!(field.input.anchor(), 1);
                assert_eq!(field.input.selected_text().as_deref(), Some("dit"));
                // The model's undo history belongs to the portable editing engine; macOS
                // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
                #[cfg(not(target_os = "macos"))]
                {
                    field.input.clear_preedit();
                    assert!(field.input.undo());
                    assert_eq!(field.input.text(), "original");
                    assert!(field.input.redo());
                }
                field.input.set_selection(1, 4);
            });
        }
    }
}
