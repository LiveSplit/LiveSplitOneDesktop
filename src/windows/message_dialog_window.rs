//! Message/confirmation dialog content and its keyboard/button lifecycle.
//!
//! The application supplies ownership, text, live language, captured appearance
//! and native theme. Styles remain construction snapshots; language labels stay live.
//! Native window management remains in the runtime. Callbacks stay on the UI thread
//! and retain initial activation suppression and default/cancel button semantics.

use livesplit_gui::FrameRequest;
use std::time::{Duration, Instant};

use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, GuiResult, WindowDefinition,
    WindowKey,
    accesskit::ActionRequest,
    icons::{CIRCLE_QUESTION_MARK_ICON, CIRCLE_X_ICON},
    skia_safe::{Canvas, Rect},
    theme::Appearance,
    widgets::{
        Align, ButtonData, ButtonWidget, Column, DialogScaffold, Flexible, HorizontalAlign,
        IconStyle, IconWidget, Row, Spacer, TextBlockStyle, TextBlockWidget, VerticalAlign, Widget,
        WidgetEvent, WidgetUpdate,
    },
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        event::ElementState,
        keyboard::{Key, NamedKey},
        window::{Theme, WindowAttributes},
    },
};

use super::{
    DialogButtonConfig, DialogButtonLabel, MessageDialogKind, QuestionDialogConfig, WindowContent,
    WindowWidget, with_main_window_icon,
};
use crate::{localization::LanguageHandle, window_commands::MessageDialogCommand};

pub(crate) struct MessageDialogWindow {
    // FIXME: Message dialogs and text-prompt dialogs duplicate the same OS
    // window definition, initial-focus handling, Enter/Escape routing, footer
    // button activation, rendering, and accessibility boilerplate. Keep the
    // content-specific body widgets separate, but introduce a generic dialog
    // shell/builder so all dialog windows share default/cancel button semantics
    // and future modality fixes in one place.
    key: WindowKey,
    owner: WindowKey,
    title: String,
    buttons: Vec<DialogButtonConfig>,
    default_button: usize,
    cancel_button: Option<usize>,
    root: DialogScaffold<DialogButtonAction>,
    initial_focus_applied: bool,
    opened_at: Instant,
}

const INITIAL_DIALOG_ACTIVATION_SUPPRESSION: Duration = Duration::from_millis(150);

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
        Self::new(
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
        Self::new(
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

    fn new(
        key: WindowKey,
        owner: WindowKey,
        config: DialogWindowConfig,
        language: LanguageHandle,
        appearance: Appearance,
    ) -> Self {
        Self {
            key,
            owner,
            title: config.title.clone(),
            buttons: config.buttons.clone(),
            default_button: config.default_button,
            cancel_button: config.cancel_button,
            root: message_dialog_root(
                config.description,
                config.kind,
                &config.buttons,
                language,
                appearance,
            ),
            initial_focus_applied: false,
            opened_at: Instant::now(),
        }
    }

    fn activate_button(&self, index: usize) -> WidgetUpdate<MessageDialogCommand> {
        WidgetUpdate::redraw_with(MessageDialogCommand {
            dialog: self.key,
            next: self
                .buttons
                .get(index)
                .and_then(|button| button.command.clone()),
        })
    }

    fn suppress_initial_activation(&self) -> bool {
        self.opened_at.elapsed() < INITIAL_DIALOG_ACTIVATION_SUPPRESSION
    }
}

impl WindowContent for MessageDialogWindow {
    fn definition(&self, theme: Option<Theme>) -> WindowDefinition {
        WindowDefinition::new(
            self.key,
            with_main_window_icon(
                WindowAttributes::default()
                    .with_title(self.title.as_str())
                    .with_resizable(false)
                    .with_surface_size(LogicalSize::new(420.0, 190.0))
                    .with_min_surface_size(LogicalSize::new(360.0, 170.0)),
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

impl livesplit_gui::WindowPresentation for MessageDialogWindow {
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
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}

impl WindowWidget for MessageDialogWindow {
    type Command = MessageDialogCommand;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<MessageDialogCommand> {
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
                        return self.activate_button(self.default_button);
                    }
                    Key::Named(NamedKey::Escape) => {
                        if let Some(index) = self.cancel_button {
                            return self.activate_button(index);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }

        let update = self.root.handle_event(event);
        if let Some(action) = update.message {
            if self.suppress_initial_activation() {
                return WidgetUpdate::none();
            }
            return self.activate_button(action.index);
        }
        update.map_message(|_| unreachable!("dialog buttons are handled above"))
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<MessageDialogCommand> {
        let update = self.root.handle_accessibility_action(path, request);
        if let Some(action) = update.message {
            return self.activate_button(action.index);
        }
        update.map_message(|_| unreachable!("dialog buttons are handled above"))
    }
}

#[derive(Clone)]
struct DialogButtonAction {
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
                row.push(ButtonWidget::with_style(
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
    let content = TextBlockWidget::new(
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
            .push(error_icon())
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

fn error_icon() -> IconWidget {
    IconWidget::from_definition(&CIRCLE_X_ICON)
        .expect("message dialog icon definition should be valid")
        .with_style(IconStyle {
            size: 28.0,
            color: livesplit_gui::skia_safe::Color::from_rgb(255, 0, 0),
            stroke_width: 2.0,
            absolute_stroke_width: true,
        })
}

fn question_icon(appearance: Appearance) -> IconWidget {
    IconWidget::from_definition(&CIRCLE_QUESTION_MARK_ICON)
        .expect("question dialog icon definition should be valid")
        .with_style(IconStyle {
            size: 28.0,
            color: appearance.text_color(),
            stroke_width: 2.0,
            absolute_stroke_width: true,
        })
}
