//! Message/confirmation body construction and typed button responses.
//!
//! The shared dialog shell owns native definitions, presentation and input routing.
//! Callers supply localized text, live language and captured appearance; the body
//! remains retained and responses carry only the owning dialog's continuation.

use crate::{
    localization::LanguageHandle,
    window_commands::MessageDialogCommand,
    windows::{
        DialogButtonConfig, DialogButtonLabel, MessageDialogKind, QuestionDialogConfig,
        dialog_shell::{
            ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction, DialogWindow,
            InitialFocus,
        },
    },
};
use livesplit_gui::{
    WindowKey,
    icons::{CIRCLE_QUESTION_MARK_ICON, CIRCLE_X_ICON},
    skia_safe::Color,
    theme::Appearance,
    widgets::{
        Align, Button, ButtonData, Column, DialogScaffold, Flexible, HorizontalAlign, Icon,
        IconStyle, Row, Spacer, TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
    },
    winit::dpi::LogicalSize,
};
use std::borrow::Cow;

pub type MessageDialogWindow = DialogWindow<MessageDialogContent>;

pub struct MessageDialogContent {
    title: String,
    buttons: Vec<DialogButtonConfig>,
    default_button: usize,
    cancel_button: Option<usize>,
}

// Logical client dimensions retain the message/question body's established bounds.
const GEOMETRY: DialogGeometry = DialogGeometry {
    initial: LogicalSize::new(420.0, 190.0),
    minimum: LogicalSize::new(360.0, 170.0),
};

struct DialogWindowConfig {
    title: String,
    description: String,
    kind: MessageDialogKind,
    buttons: Vec<DialogButtonConfig>,
    default_button: usize,
    cancel_button: Option<usize>,
}

impl MessageDialogWindow {
    pub fn message(
        key: WindowKey,
        owner: WindowKey,
        title: String,
        description: String,
        kind: MessageDialogKind,
        language: LanguageHandle,
        appearance: Appearance,
    ) -> Self {
        Self::from_config(
            key,
            owner,
            DialogWindowConfig {
                title,
                description,
                kind,
                buttons: vec![DialogButtonConfig::new(DialogButtonLabel::Ok, None)],
                default_button: 0,
                cancel_button: Some(0),
            },
            language,
            appearance,
        )
    }

    pub fn question(
        key: WindowKey,
        owner: WindowKey,
        config: QuestionDialogConfig,
        language: LanguageHandle,
        appearance: Appearance,
    ) -> Self {
        Self::from_config(
            key,
            owner,
            DialogWindowConfig {
                title: config.title,
                description: config.description,
                kind: MessageDialogKind::Question,
                buttons: config.buttons,
                default_button: config.default_button,
                cancel_button: config.cancel_button,
            },
            language,
            appearance,
        )
    }

    fn from_config(
        key: WindowKey,
        owner: WindowKey,
        config: DialogWindowConfig,
        language: LanguageHandle,
        appearance: Appearance,
    ) -> Self {
        let root = message_dialog_root(
            config.description,
            config.kind,
            &config.buttons,
            language,
            appearance,
        );
        Self::with_content(
            key,
            owner,
            GEOMETRY,
            DialogInteraction {
                focus: InitialFocus::First,
                activation: ActivationPolicy::Guarded,
            },
            MessageDialogContent {
                title: config.title,
                buttons: config.buttons,
                default_button: config.default_button,
                cancel_button: config.cancel_button,
            },
            root,
        )
    }
}

impl MessageDialogContent {
    fn button_command(&self, key: WindowKey, index: usize) -> MessageDialogCommand {
        MessageDialogCommand {
            dialog: key,
            next: self
                .buttons
                .get(index)
                .and_then(|button| button.command.clone()),
        }
    }
}

impl DialogContent for MessageDialogContent {
    type Action = DialogButtonAction;
    type Command = MessageDialogCommand;

    fn title(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.title)
    }

    fn default_command(&self, key: WindowKey) -> Option<MessageDialogCommand> {
        Some(self.button_command(key, self.default_button))
    }

    fn cancel_command(&self, key: WindowKey) -> Option<MessageDialogCommand> {
        self.cancel_button
            .map(|index| self.button_command(key, index))
    }

    fn activate(&self, key: WindowKey, action: DialogButtonAction) -> Update<MessageDialogCommand> {
        Update::redraw_with(self.button_command(key, action.index))
    }
}

#[derive(Clone)]
pub struct DialogButtonAction {
    index: usize,
    label: DialogButtonLabel,
    // Live labels must not rebuild the scaffold and discard its focus state.
    language: LanguageHandle,
}

impl ButtonData for DialogButtonAction {
    fn label(&self) -> &str {
        self.label.resolve(self.language.get())
    }
}

fn message_dialog_root(
    description: String,
    kind: MessageDialogKind,
    buttons: &[DialogButtonConfig],
    language: LanguageHandle,
    appearance: Appearance,
) -> DialogScaffold<DialogButtonAction> {
    let footer =
        buttons
            .iter()
            .enumerate()
            .fold(Row::new().spacing(12.0), |row, (index, button)| {
                row.push(Button::with_style(
                    DialogButtonAction {
                        index,
                        label: button.label,
                        language: language.clone(),
                    },
                    appearance.dialog_button_style(),
                ))
            });

    DialogScaffold::new(
        Column::new().push(
            Flexible::new(message_dialog_body(description, kind, appearance))
                .grow(1.0)
                .shrink(1.0)
                .min_height(0.0),
        ),
        Align::new(footer)
            .horizontal(HorizontalAlign::End)
            .vertical(VerticalAlign::Center),
        appearance.dialog_scroll_style(),
        appearance.dialog_footer_style(),
    )
}

fn message_dialog_body(
    description: String,
    kind: MessageDialogKind,
    appearance: Appearance,
) -> impl Widget<DialogButtonAction> {
    let content = TextBlock::new(
        description,
        TextBlockStyle {
            wrap: true,
            ..appearance.body_text_style()
        },
    );

    let content = if kind == MessageDialogKind::Error {
        Row::new()
            .spacing(14.0)
            .vertical_align(VerticalAlign::Start)
            .push(error_icon(appearance))
            .push(Flexible::new(content).grow(1.0).shrink(1.0).min_width(0.0))
    } else if kind == MessageDialogKind::Question {
        Row::new()
            .spacing(14.0)
            .vertical_align(VerticalAlign::Start)
            .push(question_icon(appearance))
            .push(Flexible::new(content).grow(1.0).shrink(1.0).min_width(0.0))
    } else {
        // Informational dialogs intentionally stay visually lightweight. Errors
        // and questions benefit from an icon because the dialog needs to draw
        // attention to a specific severity or decision, while pure
        // informational messages would just repeat what the text already says.
        Row::new().push(Flexible::new(content).grow(1.0).shrink(1.0).min_width(0.0))
    };

    Column::new()
        .spacing(12.0)
        .push(content)
        .push(Flexible::new(Spacer::new(0.0)).grow(1.0).min_height(0.0))
}

fn error_icon(appearance: Appearance) -> Icon {
    Icon::from_definition(&CIRCLE_X_ICON)
        .expect("message dialog icon definition should be valid")
        .with_style(IconStyle {
            size: 28.0,
            // Keep the recognizable error shape when a custom contrast palette
            // makes the ordinary red accent unreadable against its canvas.
            color: if appearance.has_forced_colors() {
                appearance.text_color()
            } else {
                Color::from_rgb(255, 0, 0)
            },
            stroke_width: 2.0,
            absolute_stroke_width: true,
        })
}

fn question_icon(appearance: Appearance) -> Icon {
    Icon::from_definition(&CIRCLE_QUESTION_MARK_ICON)
        .expect("question dialog icon definition should be valid")
        .with_style(IconStyle {
            size: 28.0,
            color: appearance.text_color(),
            stroke_width: 2.0,
            absolute_stroke_width: true,
        })
}
