use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, GuiResult, WindowDefinition, WindowKey,
    accesskit::ActionRequest,
    icons::CIRCLE_X_ICON,
    skia_safe::{Canvas, FontMgr, Rect},
    theme::{body_text_style, dialog_button_style},
    widgets::{
        Align, ButtonData, ButtonWidget, Column, DialogScaffold, Flexible, HorizontalAlign,
        IconStyle, IconWidget, Row, Spacer, TextBlockStyle, TextBlockWidget, VerticalAlign, Widget,
        WidgetEvent, WidgetUpdate,
    },
    winit::{
        dpi::LogicalSize,
        event::ElementState,
        keyboard::{Key, NamedKey},
        window::{CursorIcon, Window},
    },
};

use crate::localization::{Label, resolve_current};

use super::{
    AppCommand, MessageDialogKind, WindowWidget, current_window_theme, with_main_window_icon,
};

pub struct MessageDialogWindow {
    key: WindowKey,
    owner: WindowKey,
    title: String,
    root: DialogScaffold<MessageDialogAction>,
    initial_focus_applied: bool,
}

impl MessageDialogWindow {
    pub fn new(
        key: WindowKey,
        owner: WindowKey,
        title: String,
        description: String,
        kind: MessageDialogKind,
    ) -> Self {
        Self {
            key,
            owner,
            title: title.clone(),
            root: message_dialog_root(description, kind),
            initial_focus_applied: false,
        }
    }
}

impl WindowWidget for MessageDialogWindow {
    fn definition(&self) -> WindowDefinition {
        WindowDefinition::new(
            self.key,
            with_main_window_icon(
                Window::default_attributes()
                    .with_title(self.title.as_str())
                    .with_resizable(false)
                    .with_inner_size(LogicalSize::new(420.0, 190.0))
                    .with_min_inner_size(LogicalSize::new(360.0, 170.0)),
            ),
        )
        .dialog(self.owner)
        .theme(current_window_theme())
    }

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<AppCommand> {
        match &event {
            WidgetEvent::Focused(true) if !self.initial_focus_applied => {
                self.initial_focus_applied = true;
                return WidgetUpdate::redraw_if(self.root.focus_first());
            }
            WidgetEvent::KeyboardInput(key_event)
                if key_event.state == ElementState::Pressed
                    && matches!(
                        key_event.logical_key,
                        Key::Named(NamedKey::Enter | NamedKey::Escape)
                    ) =>
            {
                return WidgetUpdate::redraw_with(AppCommand::CloseWindow(self.key));
            }
            _ => {}
        }

        let update = self.root.handle_event(event);
        if update.message.is_some() {
            return WidgetUpdate::redraw_with(AppCommand::CloseWindow(self.key));
        }
        update.map_message(|_| AppCommand::CloseWindow(self.key))
    }

    fn next_frame_at(&self) -> Option<std::time::Instant> {
        self.root.next_frame_at()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        width: f32,
        height: f32,
        caret_visible: bool,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.root
            .render(canvas, font_manager, width, height, caret_visible)
            .map(|()| None)
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }

    fn owner_window_key(&self) -> Option<WindowKey> {
        Some(self.owner)
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        font_manager: &FontMgr,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        self.root
            .layout(font_manager, Rect::from_xywh(0.0, 0.0, width, height))?;
        let mut builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        let mut path = Vec::new();
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut builder, &mut path, &mut nodes);
        Ok(builder.finish(nodes))
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<AppCommand> {
        let update = self.root.handle_accessibility_action(path, request);
        if update.message.is_some() {
            return WidgetUpdate::redraw_with(AppCommand::CloseWindow(self.key));
        }
        update.map_message(|_| AppCommand::CloseWindow(self.key))
    }
}

#[derive(Clone, Copy)]
enum MessageDialogAction {
    Close,
}

impl ButtonData for MessageDialogAction {
    fn label(&self) -> &str {
        resolve_current(Label::Ok)
    }
}

fn message_dialog_root(
    description: String,
    kind: MessageDialogKind,
) -> DialogScaffold<MessageDialogAction> {
    DialogScaffold::new(
        Column::new().push(
            Flexible::new(message_dialog_body(description, kind))
                .grow(1.0)
                .shrink(1.0)
                .min_height(0.0),
        ),
        Align::new(Row::new().spacing(12.0).push(ButtonWidget::with_style(
            MessageDialogAction::Close,
            dialog_button_style(),
        )))
        .horizontal(HorizontalAlign::End)
        .vertical(VerticalAlign::Center),
    )
}

fn message_dialog_body(
    description: String,
    kind: MessageDialogKind,
) -> impl Widget<MessageDialogAction> {
    let content = TextBlockWidget::new(
        description,
        TextBlockStyle {
            wrap: true,
            ..body_text_style()
        },
    );

    let content = if kind == MessageDialogKind::Error {
        Row::new()
            .spacing(14.0)
            .vertical_align(VerticalAlign::Start)
            .push(error_icon())
            .push(Flexible::new(content).grow(1.0).shrink(1.0).min_width(0.0))
    } else {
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
