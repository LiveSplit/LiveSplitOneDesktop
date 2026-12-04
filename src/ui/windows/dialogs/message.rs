//! Message/confirmation body construction and typed button responses.
//!
//! The shared dialog shell owns native definitions, presentation and input routing.
//! Callers supply localized text and live appearance. The content retains its
//! response mapping across theme changes.

use crate::{
    localization::LanguageHandle,
    platform::dialog::{BUTTON_ORDER, ButtonOrder},
    ui::{
        commands::MessageDialogCommand,
        windows::{
            DialogButtonConfig, DialogButtonLabel, MessageDialogKind, QuestionDialogConfig,
            dialogs::{
                buttons::BUTTON_SPACING,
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
    graphics::Color,
    icons::{CIRCLE_QUESTION_MARK_ICON, CIRCLE_X_ICON},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Align, Button, ButtonData, Column, DialogScaffold, Flexible, HorizontalAlign, Icon,
        IconStyle, Row, Spacer, TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
    },
};
use std::borrow::Cow;

pub type MessageDialogWindow = DialogWindow<MessageDialogContent>;

pub struct MessageDialogContent {
    config: DialogWindowConfig,
    language: LanguageHandle,
    order: ButtonOrder,
}

// Logical client dimensions retain the message/question body's established bounds.
const GEOMETRY: DialogGeometry = DialogGeometry {
    initial: LogicalSize::new(420.0, 190.0),
    minimum: LogicalSize::new(360.0, 170.0),
    resizable: false,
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
        appearance: AppearanceHandle,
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
            BUTTON_ORDER,
        )
    }

    pub fn question(
        key: WindowKey,
        owner: WindowKey,
        config: QuestionDialogConfig,
        language: LanguageHandle,
        appearance: AppearanceHandle,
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
            BUTTON_ORDER,
        )
    }

    fn from_config(
        key: WindowKey,
        owner: WindowKey,
        config: DialogWindowConfig,
        language: LanguageHandle,
        appearance: AppearanceHandle,
        order: ButtonOrder,
    ) -> Self {
        Self::with_content(
            key,
            owner,
            GEOMETRY,
            DialogInteraction {
                focus: if order.focuses_last() {
                    InitialFocus::Last
                } else {
                    InitialFocus::First
                },
                activation: ActivationPolicy::Guarded,
            },
            MessageDialogContent {
                config,
                language,
                order,
            },
            appearance,
        )
    }
}

impl MessageDialogContent {
    fn button_command(&self, key: WindowKey, index: usize) -> MessageDialogCommand {
        MessageDialogCommand {
            dialog: key,
            next: self
                .config
                .buttons
                .get(index)
                .and_then(|button| button.command.clone()),
        }
    }
}

impl DialogContent for MessageDialogContent {
    type Action = DialogButtonAction;
    type Command = MessageDialogCommand;

    fn build_root(&self, appearance: Appearance) -> DialogScaffold<DialogButtonAction> {
        let config = &self.config;
        let scroll_style = appearance.dialog_scroll_style();
        let footer_style = appearance.dialog_footer_style();
        // This fixed-size dialog must still show the question when a translated
        // response wraps into several tall lines. Reserve the body's insets and
        // one em of readable space even at the minimum client size.
        let max_button_height = GEOMETRY.minimum.height as f32
            - footer_style.padding.top
            - footer_style.padding.bottom
            - scroll_style.content_padding.top
            - scroll_style.content_padding.bottom
            - 2.0 * scroll_style.viewport_padding
            - appearance.body_text_style().font_size;
        let footer = self
            .order
            .indices(
                config.buttons.len(),
                config.default_button,
                config.cancel_button,
            )
            .fold(Row::new().spacing(BUTTON_SPACING), |row, index| {
                row.push(
                    Button::with_style(
                        DialogButtonAction {
                            index,
                            label: config.buttons[index].label,
                            language: self.language.clone(),
                        },
                        appearance.dialog_button_style(),
                    )
                    .wrap_label_up_to(max_button_height),
                )
            });

        DialogScaffold::new(
            Column::new().push(
                Flexible::new(message_dialog_body(
                    config.description.clone(),
                    config.kind,
                    appearance,
                ))
                .grow(1.0)
                .shrink(1.0)
                .min_height(0.0),
            ),
            Align::new(footer)
                .horizontal(HorizontalAlign::End)
                .vertical(VerticalAlign::Center),
            scroll_style,
            footer_style,
        )
    }

    fn title(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.config.title)
    }

    fn default_command(&self, key: WindowKey) -> Option<MessageDialogCommand> {
        Some(self.button_command(key, self.config.default_button))
    }

    fn cancel_command(&self, key: WindowKey) -> Option<MessageDialogCommand> {
        self.config
            .cancel_button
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
            color: if appearance.has_high_contrast() {
                appearance.text_color()
            } else {
                Color::from_rgb(255, 0, 0)
            },
            stroke_width: 2.0,
            absolute_stroke_width: true,
            ..IconStyle::default()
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
            ..IconStyle::default()
        })
}

#[cfg(test)]
mod tests {
    use crate::{
        localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, locale, resolve},
        platform::dialog::ButtonOrder,
        ui::{
            commands::{DialogContinuation, SumOfBestCleaningDecision},
            windows::{
                FIRST_DIALOG_WINDOW_KEY_RAW, MAIN_WINDOW_KEY, WindowContent, WindowWidget,
                dialogs::{message::*, shell::DialogContent},
            },
        },
    };

    use livesplit_core::Lang;

    use livesplit_gui::{
        FontContext,
        accesskit::{Action, ActionRequest, Role, TreeId},
        graphics::text::FontMgr,
        theme::TextScale,
        widgets::Event,
    };

    const LABELS: [DialogButtonLabel; 3] = [
        DialogButtonLabel::Yes,
        DialogButtonLabel::No,
        DialogButtonLabel::Cancel,
    ];

    #[track_caller]
    fn question(lang: Lang, appearance: Appearance, order: ButtonOrder) -> MessageDialogWindow {
        let buttons = LABELS
            .into_iter()
            .zip([
                SumOfBestCleaningDecision::Apply,
                SumOfBestCleaningDecision::Skip,
                SumOfBestCleaningDecision::Cancel,
            ])
            .map(|(label, decision)| {
                DialogButtonConfig::new(
                    label,
                    Some(DialogContinuation::RespondSumOfBestCleaning(decision)),
                )
            })
            .collect();

        MessageDialogWindow::from_config(
            WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW),
            MAIN_WINDOW_KEY,
            DialogWindowConfig {
                title: "fixture.question".into(),
                description: resolve(Label::HardwareAccelerationDescription, lang).into(),
                kind: MessageDialogKind::Question,
                buttons,
                // The default deliberately differs from the first response:
                // choosing by visual position would accept the wrong decision.
                default_button: 1,
                cancel_button: Some(2),
            },
            LiveLanguage::new(lang).reader(),
            livesplit_gui::theme::LiveAppearance::new(appearance).reader(),
            order,
        )
    }

    #[track_caller]
    fn response_index(command: MessageDialogCommand) -> usize {
        match command.next {
            Some(DialogContinuation::RespondSumOfBestCleaning(decision)) => match decision {
                SumOfBestCleaningDecision::Apply => 0,
                SumOfBestCleaningDecision::Skip => 1,
                SumOfBestCleaningDecision::Cancel => 2,
            },
            _ => panic!("fixture buttons retain their original responses"),
        }
    }

    #[test]
    fn enlarged_text_wraps_a_translated_body_and_keeps_each_footer_action_in_view() {
        let fonts = FontContext::new(FontMgr::new());
        for &lang in SUPPORTED_LANGUAGES {
            let text = resolve(Label::HardwareAccelerationDescription, lang).to_owned();
            let language = locale(lang);
            let mut previous_height = 0.0;
            for factor in [1.0, 2.25, 3.0] {
                let appearance = Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap());
                let mut body =
                    message_dialog_body(text.clone(), MessageDialogKind::Question, appearance);
                let height = body
                    .measure(&fonts, GEOMETRY.minimum.width as f32)
                    .unwrap()
                    .height;
                assert!(height > previous_height, "{language} at {factor}");
                previous_height = height;

                let mut dialog = question(lang, appearance, ButtonOrder::Declared);
                let (tree, _) = dialog
                    .accessibility_tree(
                        "dialog",
                        &fonts,
                        GEOMETRY.minimum.width as f32,
                        GEOMETRY.minimum.height as f32,
                    )
                    .unwrap()
                    .into_parts();
                let buttons: Vec<_> = tree
                    .nodes
                    .iter()
                    .filter(|(_, node)| node.role() == Role::Button)
                    .collect();
                assert_eq!(buttons.len(), LABELS.len());
                for (_, button) in buttons {
                    let rect = button.bounds().unwrap();
                    assert!(
                        rect.x0 >= 0.0 && rect.x1 <= GEOMETRY.minimum.width && rect.x1 > rect.x0,
                        "{language} at {factor}: {rect:?}"
                    );
                    assert!(
                        rect.y0 >= 0.0 && rect.y1 <= GEOMETRY.minimum.height && rect.y1 > rect.y0,
                        "{language} at {factor}, {:?}: {rect:?}",
                        button.label()
                    );
                }
            }
        }
    }

    #[test]
    fn native_order_keeps_question_geometry_focus_and_responses_consistent() {
        let fonts = FontContext::new(FontMgr::new());
        let key = WindowKey::new(FIRST_DIALOG_WINDOW_KEY_RAW);

        for &lang in SUPPORTED_LANGUAGES {
            for appearance in [Appearance::Light, Appearance::Dark] {
                for (order, expected, initial) in [
                    (ButtonOrder::Declared, [0, 1, 2], 0),
                    (ButtonOrder::DefaultLast, [0, 2, 1], 1),
                ] {
                    let mut dialog = question(lang, appearance, order);
                    dialog.handle_event(Event::Focused(true));
                    let (tree, paths) = dialog
                        .accessibility_tree(
                            "fixture.question",
                            &fonts,
                            GEOMETRY.initial.width as f32,
                            GEOMETRY.initial.height as f32,
                        )
                        .unwrap()
                        .into_parts();
                    let buttons: Vec<_> = tree
                        .nodes
                        .iter()
                        .filter(|(_, node)| node.role() == Role::Button)
                        .collect();
                    assert_eq!(buttons.len(), LABELS.len());

                    assert_eq!(
                        buttons
                            .iter()
                            .map(|(_, node)| node.label().unwrap())
                            .collect::<Vec<_>>(),
                        expected.map(|index| LABELS[index].resolve(lang))
                    );

                    assert_eq!(
                        tree.focus,
                        buttons[expected.iter().position(|index| *index == initial).unwrap()].0
                    );

                    for (position, (id, node)) in buttons.iter().enumerate() {
                        let bounds = node.bounds().unwrap();
                        assert!(bounds.x0 >= 0.0 && bounds.x1 <= GEOMETRY.initial.width);

                        if position > 0 {
                            assert!(buttons[position - 1].1.bounds().unwrap().x1 < bounds.x0);
                        }

                        let command = dialog
                            .handle_accessibility_action(
                                &paths[id],
                                &ActionRequest {
                                    action: Action::Click,
                                    target_tree: TreeId::ROOT,
                                    target_node: *id,
                                    data: None,
                                },
                            )
                            .message
                            .unwrap();
                        assert_eq!(response_index(command), expected[position]);
                    }

                    assert_eq!(
                        response_index(dialog.content().default_command(key).unwrap()),
                        1
                    );

                    assert_eq!(
                        response_index(dialog.content().cancel_command(key).unwrap()),
                        2
                    );
                }
            }
        }
    }
}
