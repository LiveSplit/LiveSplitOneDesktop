//! Text-prompt dialog content, editing and submit/cancel routing.
//!
//! The application supplies ownership, localized text, live language, captured
//! appearance and native theme; native resources belong to the runtime. Styles stay
//! construction snapshots. UI-thread callbacks preserve input
//! focus, activation suppression and the prompt's default/cancel semantics.

use livesplit_gui::FrameRequest;
use std::time::{Duration, Instant};

use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, GuiResult, WindowDefinition,
    WindowKey,
    accesskit::ActionRequest,
    skia_safe::{Canvas, Rect},
    text_input::{TextInput, TextInputStyle},
    theme::{Appearance, FONT_SIZE_TEXT_BOX},
    widgets::{
        Align, ButtonData, ButtonWidget, Column, DialogScaffold, Flexible, HorizontalAlign, Row,
        Spacer, TextBlockWidget, TextInputChrome, TextInputHandle, TextInputWidget, VerticalAlign,
        Widget, WidgetEvent, WidgetUpdate,
    },
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        event::ElementState,
        keyboard::{Key, NamedKey},
        window::{Theme, WindowAttributes},
    },
};

use crate::{
    localization::{Label, LanguageHandle, resolve},
    window_commands::TextPromptCommand,
};

use super::{
    TextPromptDialogConfig, TextPromptSubmit, WindowContent, WindowWidget, with_main_window_icon,
};

pub(crate) struct TextPromptDialogWindow {
    // FIXME: This repeats the same dialog-window shell that
    // `MessageDialogWindow` implements. Once a generic dialog shell exists,
    // this type should only describe its prompt body, input validation, and
    // submit command; focus setup, footer navigation, accessibility tree
    // construction, and OS window attributes should be shared dialog code.
    key: WindowKey,
    owner: WindowKey,
    title: String,
    submit: TextPromptSubmit,
    input: TextInputHandle<TextPromptFieldChrome>,
    root: DialogScaffold<TextPromptDialogAction>,
    initial_focus_applied: bool,
    opened_at: Instant,
}

const INITIAL_DIALOG_ACTIVATION_SUPPRESSION: Duration = Duration::from_millis(150);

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

        Self {
            key,
            owner,
            title: config.title,
            submit: config.submit,
            input: input.clone(),
            root: text_prompt_dialog_root(
                config.description,
                config.confirm_label,
                input,
                language,
                appearance,
                popups,
            ),
            initial_focus_applied: false,
            opened_at: Instant::now(),
        }
    }

    fn submit_update(&self) -> WidgetUpdate<TextPromptCommand> {
        WidgetUpdate::redraw_with(TextPromptCommand::Submit {
            dialog: self.key,
            submit: self.submit.clone(),
            text: self.input.text(),
        })
    }

    fn suppress_initial_activation(&self) -> bool {
        self.opened_at.elapsed() < INITIAL_DIALOG_ACTIVATION_SUPPRESSION
    }
}

impl WindowContent for TextPromptDialogWindow {
    fn definition(&self, theme: Option<Theme>) -> WindowDefinition {
        WindowDefinition::new(
            self.key,
            with_main_window_icon(
                WindowAttributes::default()
                    .with_title(self.title.as_str())
                    .with_resizable(false)
                    .with_surface_size(LogicalSize::new(420.0, 200.0))
                    .with_min_surface_size(LogicalSize::new(380.0, 180.0)),
            ),
        )
        .dialog(self.owner)
        .theme(theme)
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        self.root
            .layout(fonts, Rect::from_xywh(0.0, 0.0, width, height))?;
        let mut builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        let mut path = Vec::new();
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut builder, &mut path, &mut nodes);
        Ok(builder.finish(nodes))
    }
}

impl livesplit_gui::WindowPresentation for TextPromptDialogWindow {
    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: livesplit_gui::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.root
            .render(canvas, fonts, width, height, render_state)
            .map(|()| None)
    }

    fn ime_allowed(&self) -> bool {
        // Text prompt dialogs own a real OS window. If the window boundary does
        // not surface the focused text field's IME state, the application keeps
        // native IME disabled for that dialog even though the inner
        // `TextInputWidget` is ready to handle `WidgetEvent::Ime` updates.
        // Forwarding the scaffold's state here fixes all prompt-style dialogs,
        // including "Add Variable", without duplicating input-specific logic.
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}

impl WindowWidget for TextPromptDialogWindow {
    type Command = TextPromptCommand;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<TextPromptCommand> {
        match &event {
            WidgetEvent::Focused(true) if !self.initial_focus_applied => {
                self.initial_focus_applied = true;
                return WidgetUpdate::redraw_if(self.root.focus_first());
            }
            WidgetEvent::KeyboardInput(key_event) if key_event.state == ElementState::Pressed => {
                // Winit reports Space as a character. Suppress it too so the
                // key that opened the dialog cannot immediately activate it.
                if self.suppress_initial_activation()
                    && matches!(
                        key_event.logical_key.as_ref(),
                        Key::Named(NamedKey::Enter | NamedKey::Escape) | Key::Character(" ")
                    )
                {
                    return WidgetUpdate::none();
                }

                match key_event.logical_key {
                    Key::Named(NamedKey::Enter) if !self.root.footer_has_focus() => {
                        return self.submit_update();
                    }
                    Key::Named(NamedKey::Escape) => {
                        return WidgetUpdate::redraw_with(TextPromptCommand::Close(self.key));
                    }
                    _ => {}
                }
            }
            _ => {}
        }

        let update = self.root.handle_event(event);
        match update.message {
            Some(TextPromptDialogAction::Confirm(_)) if self.suppress_initial_activation() => {
                WidgetUpdate::none()
            }
            Some(TextPromptDialogAction::Confirm(_)) => self.submit_update(),
            Some(TextPromptDialogAction::Cancel(_)) => {
                if self.suppress_initial_activation() {
                    return WidgetUpdate::none();
                }
                WidgetUpdate::redraw_with(TextPromptCommand::Close(self.key))
            }
            None => update.map_message(|_| unreachable!("text prompt actions are handled above")),
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<TextPromptCommand> {
        let update = self.root.handle_accessibility_action(path, request);
        match update.message {
            Some(TextPromptDialogAction::Confirm(_)) => self.submit_update(),
            Some(TextPromptDialogAction::Cancel(_)) => {
                WidgetUpdate::redraw_with(TextPromptCommand::Close(self.key))
            }
            None => update.map_message(|_| unreachable!("text prompt actions are handled above")),
        }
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
enum TextPromptDialogAction {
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

    use super::*;
    use crate::localization::{LiveLanguage, SUPPORTED_LANGUAGES};
    use livesplit_core::Lang;

    #[test]
    fn live_cancel_updates_preserve_input_selection_and_undo_history() {
        let mut language = LiveLanguage::new(Lang::English);
        let prompt = TextPromptDialogWindow::new(
            WindowKey::new(crate::windows::FIRST_DIALOG_WINDOW_KEY_RAW),
            super::super::MAIN_WINDOW_KEY,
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
            &livesplit_gui::PopupCommandQueue::new().producer(),
        );
        prompt.input.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text("edited");
            field.input.set_selection(1, 4);
        });
        for &lang in SUPPORTED_LANGUAGES {
            language.set(lang);
            prompt.input.with_field_mut(|field| {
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
