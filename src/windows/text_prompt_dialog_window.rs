//! Text-prompt body, retained editing state and submit/cancel responses.
//!
//! The shared dialog shell owns window definition, presentation, focus and input
//! routing. Callers supply localized text, live language and captured appearance;
//! validation and application effects remain outside this retained body.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    window_commands::TextPromptCommand,
    windows::{
        TextPromptDialogConfig, TextPromptSubmit,
        dialog_shell::{
            ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction, DialogWindow,
            InitialFocus,
        },
    },
};
use livesplit_gui::{
    WindowKey,
    text_input::{TextInput, TextInputStyle},
    theme::{Appearance, FONT_SIZE_TEXT_BOX},
    widgets::{
        Align, ButtonData, ButtonWidget, Column, DialogScaffold, Flexible, HorizontalAlign, Row,
        Spacer, TextBlockWidget, TextInputChrome, TextInputHandle, TextInputWidget, VerticalAlign,
        WidgetUpdate,
    },
    winit::dpi::LogicalSize,
};
use std::borrow::Cow;

pub type TextPromptDialogWindow = DialogWindow<TextPromptContent>;

pub struct TextPromptContent {
    title: String,
    submit: TextPromptSubmit,
    input: TextInputHandle<TextPromptFieldChrome>,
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
        appearance: Appearance,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        let input = TextInputHandle::new(
            TextPromptFieldChrome {
                label: config.label,
                placeholder: config.placeholder,
                style: appearance.text_input_style(FONT_SIZE_TEXT_BOX),
            },
            config.default_value,
            false,
        );

        let root = text_prompt_dialog_root(
            config.description,
            config.confirm_label,
            input.clone(),
            language,
            appearance,
            popups,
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
            },
            root,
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
    ) -> WidgetUpdate<TextPromptCommand> {
        WidgetUpdate::redraw_with(match action {
            TextPromptDialogAction::Confirm(_) => self.submit_command(key),
            TextPromptDialogAction::Cancel(_) => TextPromptCommand::Close(key),
        })
    }
}

#[derive(Clone)]
struct TextPromptFieldChrome {
    label: String,
    placeholder: String,
    style: TextInputStyle,
}

impl TextInputChrome for TextPromptFieldChrome {
    fn label(&self) -> &str {
        &self.label
    }

    fn placeholder(&self) -> &str {
        &self.placeholder
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        self.style.clone()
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
            .push(TextBlockWidget::new(
                description,
                appearance.muted_text_style(),
            ))
            .push(TextInputWidget::new(input, popups))
            .push(Flexible::new(Spacer::new(0.0)).grow(1.0).min_height(0.0)),
        Align::new(
            Row::new()
                .spacing(12.0)
                .push(ButtonWidget::with_style(
                    TextPromptDialogAction::Confirm(confirm_label),
                    appearance.dialog_button_style(),
                ))
                .push(ButtonWidget::with_style(
                    TextPromptDialogAction::Cancel(language),
                    appearance.dialog_button_style(),
                )),
        )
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
    use livesplit_gui::PopupCommandQueue;

    #[test]
    fn live_cancel_updates_preserve_input_selection_and_undo_history() {
        let mut language = LiveLanguage::new(Lang::English);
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
            Appearance::Dark,
            &PopupCommandQueue::new().producer(),
        );
        prompt.content().input.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text("edited");
            field.input.set_selection(1, 4);
        });

        for &lang in SUPPORTED_LANGUAGES {
            language.set(lang);
            prompt.content().input.with_field_mut(|field| {
                assert_eq!(field.input.text(), "edited");
                assert_eq!(field.input.anchor(), 1);
                assert_eq!(field.input.selected_text().as_deref(), Some("dit"));
                assert!(field.input.undo());
                assert_eq!(field.input.text(), "original");
                assert!(field.input.redo());
                field.input.set_selection(1, 4);
            });
        }
    }
}
