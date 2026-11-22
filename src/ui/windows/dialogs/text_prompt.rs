//! Single-field prompts with retained text input or a comparison selector.
//!
//! The shared dialog shell owns window definition, presentation, focus and input
//! routing. Callers supply localized text and live language/appearance readers;
//! validation and application effects remain outside this retained body.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        commands::{PromptDialogConfig, TextPromptCommand},
        editor_controls::EditorControls,
        windows::{
            TextPromptSubmit,
            dialogs::{
                buttons::confirmation_row,
                shell::{
                    ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction,
                    DialogWindow, InitialFocus,
                },
            },
        },
    },
};
use livesplit_gui::{
    WindowKey,
    dpi::LogicalSize,
    text_input::{TextInput as TextInputModel, TextInputContent, TextInputStyle},
    theme::{
        Appearance, AppearanceHandle, COMPACT_CONTROL_PADDING_X, COMPACT_CONTROL_PADDING_Y,
        FONT_SIZE_CONTROL,
    },
    widgets::{
        Align, Button, ButtonData, Column, DialogScaffold, Dropdown, DropdownHandle,
        HorizontalAlign, TextBlock, TextInputChrome, TextInputHandle, Update, VerticalAlign,
    },
};
use std::borrow::Cow;

pub type TextPromptDialogWindow = DialogWindow<TextPromptContent>;

pub struct TextPromptContent {
    title: String,
    input: PromptField,
    description: String,
    confirm_label: String,
    language: LanguageHandle,
    controls: EditorControls,
}

// The same field owns both the mounted control's model and its submission.
// A comparison can therefore only come from the list the user saw.
enum PromptField {
    Text {
        handle: TextInputHandle<TextPromptFieldChrome>,
        submit: TextPromptSubmit,
    },
    CopyComparison(DropdownHandle),
}

// Logical client bounds give the prompt's input and footer their intended size.
const GEOMETRY: DialogGeometry = DialogGeometry {
    initial: LogicalSize::new(420.0, 200.0),
    minimum: LogicalSize::new(380.0, 180.0),
    resizable: false,
};

impl TextPromptDialogWindow {
    pub fn new(
        key: WindowKey,
        owner: WindowKey,
        config: PromptDialogConfig,
        language: LanguageHandle,
        appearance: AppearanceHandle,
        controls: &EditorControls,
    ) -> Self {
        let (title, description, confirm_label, input) = match config {
            PromptDialogConfig::Text(config) => {
                let handle = TextInputHandle::new(
                    TextPromptFieldChrome {
                        accessible_name: config.label,
                        content: content(&config.submit),
                        appearance: appearance.clone(),
                    },
                    config.default_value,
                    false,
                );
                (
                    config.title,
                    config.description,
                    config.confirm_label,
                    PromptField::Text {
                        handle,
                        submit: config.submit,
                    },
                )
            }
            PromptDialogConfig::CopyComparison { comparisons } => {
                let lang = language.get();
                (
                    resolve(Label::CopyComparison, lang).into(),
                    resolve(Label::CopyComparisonPrompt, lang).into(),
                    resolve(Label::CopyAction, lang).into(),
                    PromptField::CopyComparison(DropdownHandle::new(comparisons, Some(0))),
                )
            }
        };

        Self::with_content(
            key,
            owner,
            GEOMETRY,
            DialogInteraction {
                focus: InitialFocus::First,
                activation: ActivationPolicy::Guarded,
            },
            TextPromptContent {
                title,
                input,
                description,
                confirm_label,
                language,
                controls: controls.clone(),
            },
            appearance,
        )
    }
}

impl TextPromptContent {
    fn submit_command(&self, dialog: WindowKey) -> Option<TextPromptCommand> {
        Some(match &self.input {
            PromptField::Text { handle, submit } => TextPromptCommand::Submit {
                dialog,
                submit: submit.clone(),
                text: handle.text(),
            },
            PromptField::CopyComparison(choices) => TextPromptCommand::CopyComparison {
                dialog,
                comparison: choices.selected_text()?,
            },
        })
    }
}

impl DialogContent for TextPromptContent {
    type Action = TextPromptDialogAction;
    type Command = TextPromptCommand;

    fn build_root(&self, appearance: Appearance) -> DialogScaffold<TextPromptDialogAction> {
        let body = Column::new().spacing(12.0).push(TextBlock::new(
            &self.description,
            appearance.body_text_style(),
        ));
        let (body, can_confirm) = match &self.input {
            PromptField::Text { handle, .. } => (
                body.push(self.controls.retained_input(handle.clone())),
                true,
            ),
            PromptField::CopyComparison(choices) => {
                let dropdown = Dropdown::new_with_style(
                    choices.clone(),
                    resolve(Label::SelectOption, self.language.get()),
                    appearance.dropdown_style(),
                    &self.controls.popups,
                )
                .with_accessibility_label(resolve(Label::ComparisonName, self.language.get()));
                (body.push(dropdown), choices.selected_index().is_some())
            }
        };

        DialogScaffold::new(
            body,
            Align::new(confirmation_row(
                Button::with_style(
                    TextPromptDialogAction::Confirm(self.confirm_label.clone()),
                    appearance.dialog_button_style(),
                )
                .with_enabled(can_confirm),
                Button::with_style(
                    TextPromptDialogAction::Cancel(self.language.clone()),
                    appearance.dialog_button_style(),
                ),
            ))
            .horizontal(HorizontalAlign::End)
            .vertical(VerticalAlign::Center),
            appearance.dialog_scroll_style(),
            appearance.dialog_footer_style(),
        )
    }

    fn title(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.title)
    }

    fn default_command(&self, key: WindowKey) -> Option<TextPromptCommand> {
        self.submit_command(key)
    }

    fn cancel_command(&self, key: WindowKey) -> Option<TextPromptCommand> {
        Some(TextPromptCommand::Close(key))
    }

    fn activate(
        &self,
        key: WindowKey,
        action: TextPromptDialogAction,
    ) -> Update<TextPromptCommand> {
        match action {
            TextPromptDialogAction::Confirm(_) => self
                .submit_command(key)
                .map_or_else(Update::none, Update::redraw_with),
            TextPromptDialogAction::Cancel(_) => Update::redraw_with(TextPromptCommand::Close(key)),
        }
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
        | TextPromptSubmit::RenameComparison { .. } => TextInputContent::Text,
    }
}

#[derive(Clone)]
struct TextPromptFieldChrome {
    accessible_name: String,
    content: TextInputContent,
    // The model retains the kind of input while its colors and system caret
    // width follow the owning dialog on each style query.
    appearance: AppearanceHandle,
}

impl TextInputChrome for TextPromptFieldChrome {
    fn accessibility_label(&self) -> &str {
        &self.accessible_name
    }

    fn style(&self, _input: &TextInputModel) -> TextInputStyle {
        let mut style = self.appearance.get().text_input_style(FONT_SIZE_CONTROL);
        style.padding_x = COMPACT_CONTROL_PADDING_X;
        style.padding_y = COMPACT_CONTROL_PADDING_Y;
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

#[cfg(test)]
mod tests {
    //! Input-state coverage without native windows, clipboard or global preferences.
    //! The injected publisher supplies resolved languages; editing invariants stay
    //! with the existing input model rather than a rebuilt prompt tree.

    use crate::{
        localization::{LiveLanguage, SUPPORTED_LANGUAGES},
        ui::windows::{
            FIRST_DIALOG_WINDOW_KEY_RAW, MAIN_WINDOW_KEY, TextPromptDialogConfig,
            dialogs::text_prompt::*,
        },
    };

    use livesplit_core::Lang;

    use livesplit_gui::{
        FontContext,
        graphics::text::FontMgr,
        text_input::TextInputCaption,
        theme::{CaretWidth, LiveAppearance},
        widgets::Widget,
    };

    #[track_caller]
    fn text_input(prompt: &TextPromptDialogWindow) -> &TextInputHandle<TextPromptFieldChrome> {
        let PromptField::Text { handle, .. } = &prompt.content().input else {
            panic!("expected a text prompt");
        };
        handle
    }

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
                PromptDialogConfig::Text(TextPromptDialogConfig {
                    title: String::new(),
                    description: String::new(),
                    label: "fixture.input".into(),
                    default_value: String::new(),
                    confirm_label: "fixture.confirm".into(),
                    submit,
                }),
                LiveLanguage::new(Lang::English).reader(),
                LiveAppearance::new(Appearance::Dark).reader(),
                &EditorControls::for_tests(),
            );

            text_input(&prompt).with_field_mut(|field| {
                assert_eq!(field.data.style(&field.input).content, expected);
                assert_eq!(field.input.text(), "");
                assert_eq!(field.data.caption(), TextInputCaption::None);
                assert_eq!(field.data.accessibility_label(), "fixture.input");
            });
        }
    }

    #[test]
    fn localized_prompt_instructions_and_input_fit_above_the_footer() {
        let fonts = FontContext::new(FontMgr::new());
        let appearance = LiveAppearance::new(Appearance::Dark);
        let controls = EditorControls::for_tests();

        for &lang in SUPPORTED_LANGUAGES {
            let language = LiveLanguage::new(lang);
            for (description, confirm) in [
                (Label::AddComparisonPrompt, Label::Add),
                (Label::CopyComparisonPrompt, Label::CopyAction),
                (Label::ImportComparisonPrompt, Label::Import),
                (Label::GenerateGoalComparisonPrompt, Label::Generate),
                (Label::AddVariablePrompt, Label::Add),
            ] {
                let config = match description {
                    Label::CopyComparisonPrompt => PromptDialogConfig::CopyComparison {
                        comparisons: vec!["fixture".into()],
                    },
                    _ => PromptDialogConfig::Text(TextPromptDialogConfig {
                        title: String::new(),
                        description: resolve(description, lang).into(),
                        label: resolve(Label::ComparisonName, lang).into(),
                        default_value: String::new(),
                        confirm_label: resolve(confirm, lang).into(),
                        submit: TextPromptSubmit::Add,
                    }),
                };
                let prompt = TextPromptDialogWindow::new(
                    WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW),
                    MAIN_WINDOW_KEY,
                    config,
                    language.reader(),
                    appearance.reader(),
                    &controls,
                );
                let mut root = prompt.content().build_root(appearance.get());

                // The measured scaffold includes the wrapped instruction, field,
                // scroll padding and footer. Excess height here creates a scrollbar.
                for size in [GEOMETRY.initial, GEOMETRY.minimum] {
                    let height = root.measure(&fonts, size.width as f32).unwrap().height;
                    assert!(
                        f64::from(height) <= size.height,
                        "{} prompt needs {height} px at {size:?}: {}",
                        lang.name(),
                        resolve(description, lang)
                    );
                }
            }
        }
    }

    #[test]
    fn live_cancel_updates_preserve_input_selection_and_undo_history() {
        let mut language = LiveLanguage::new(Lang::English);
        let mut appearance = LiveAppearance::new(Appearance::Dark);

        let prompt = TextPromptDialogWindow::new(
            WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW),
            MAIN_WINDOW_KEY,
            PromptDialogConfig::Text(TextPromptDialogConfig {
                title: String::new(),
                description: String::new(),
                label: String::new(),
                default_value: "original".into(),
                confirm_label: "fixture.confirm".into(),
                submit: TextPromptSubmit::AddVariable,
            }),
            language.reader(),
            appearance.reader(),
            &EditorControls::for_tests(),
        );

        text_input(&prompt).with_field_mut(|field| {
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
            text_input(&prompt).with_field_mut(|field| {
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
