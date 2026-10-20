//! Owns the existing editor shell, action rail, component list and decorative icons.
//! Synchronization and editor mutations stay outside these widgets. Callers provide
//! UI-thread handles and actions whose labels use application localization.
//! Cached chrome uses one construction snapshot; icon contents retain read-only
//! appearance readers and never rebuild controls or publish preferences.

use livesplit_gui::{
    FontContext, GuiResult,
    icons::{ARROW_DOWN_ICON, ARROW_UP_ICON, COPY_ICON, PLUS_ICON},
    skia_safe::{Canvas, Rect},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ButtonEnabledHandle, ButtonWidget, Column, Flexible, IconDefinition, IconStyle, IconWidget,
        Row, SegmentedControlHandle, SelectableListHandle, SelectableListWidget, VerticalAlign,
        Widget, WidgetEvent, WidgetMeasure, WidgetSlot, WidgetSlotHandle, WidgetUpdate,
    },
};

use crate::{
    localization::LanguageHandle,
    windows::{
        editor_common::{TRASH_ICON, editor_shell, editor_tabbed_panel},
        layout_editor_window::{ActionRailHandles, LayoutEditorAction, LayoutEditorCommand},
    },
};

#[cfg(test)]
mod tests;

// Logical pixels: keep the vector's existing compact rail slot and absolute
// stroke weight independent of font metrics and native display scaling.
const ACTION_ICON_SIZE: f32 = 22.0;
const ACTION_ICON_STROKE_WIDTH: f32 = 2.5;

fn action_rail_and_settings(
    buttons: ActionRailHandles,
    component_list: SelectableListHandle,
    settings_tab: SegmentedControlHandle,
    settings_panel: WidgetSlotHandle<LayoutEditorAction>,
    language: LanguageHandle,
    appearance: Appearance,
    live_appearance: &AppearanceHandle,
) -> Row<LayoutEditorAction> {
    let reorder_language = language.clone();
    Row::new()
        .spacing(16.0)
        .vertical_align(VerticalAlign::Start)
        .push(
            Flexible::new(editor_action_rail(
                buttons,
                language,
                appearance,
                live_appearance,
            ))
            .shrink(0.0),
        )
        .push(
            Flexible::new(
                Column::new()
                    .spacing(16.0)
                    .push(
                        SelectableListWidget::new_with_style(
                            component_list,
                            appearance.selectable_list_style(),
                        )
                        .with_reorder_message(move |index| {
                            LayoutEditorAction::new(
                                LayoutEditorCommand::MoveComponentTo(index),
                                reorder_language.clone(),
                            )
                        }),
                    )
                    .push(editor_tabbed_panel(
                        settings_tab,
                        WidgetSlot::new(settings_panel),
                        appearance,
                    )),
            )
            .grow(1.0),
        )
}

fn editor_action_rail(
    buttons: ActionRailHandles,
    language: LanguageHandle,
    appearance: Appearance,
    live_appearance: &AppearanceHandle,
) -> Column<LayoutEditorAction> {
    Column::new()
        .spacing(8.0)
        .push(
            icon_button(
                LayoutEditorAction::new(
                    LayoutEditorCommand::OpenAddComponentMenu,
                    language.clone(),
                ),
                &PLUS_ICON,
                appearance,
                live_appearance.clone(),
            )
            .opens_menu(),
        )
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::RemoveComponent, language.clone()),
            &TRASH_ICON,
            buttons.remove,
            appearance,
            live_appearance.clone(),
        ))
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::DuplicateComponent, language.clone()),
            &COPY_ICON,
            buttons.duplicate,
            appearance,
            live_appearance.clone(),
        ))
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::MoveComponentUp, language.clone()),
            &ARROW_UP_ICON,
            buttons.move_up,
            appearance,
            live_appearance.clone(),
        ))
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::MoveComponentDown, language),
            &ARROW_DOWN_ICON,
            buttons.move_down,
            appearance,
            live_appearance.clone(),
        ))
}

pub fn layout_editor_root(
    action_buttons: ActionRailHandles,
    component_list: SelectableListHandle,
    settings_tab: SegmentedControlHandle,
    settings_panel: WidgetSlotHandle<LayoutEditorAction>,
    language: LanguageHandle,
    appearance: AppearanceHandle,
) -> Column<LayoutEditorAction> {
    // The persistent controls capture one choice together. Only their decorative
    // icons keep readers; publishing colors must not replace the focused tree.
    let captured = appearance.get();
    editor_shell(
        action_rail_and_settings(
            action_buttons,
            component_list,
            settings_tab,
            settings_panel,
            language.clone(),
            captured,
            &appearance,
        ),
        LayoutEditorAction::new(LayoutEditorCommand::ConfirmClose, language.clone()),
        LayoutEditorAction::new(LayoutEditorCommand::CancelClose, language),
        captured,
    )
}

struct ActionIcon {
    icon: &'static IconDefinition,
    enabled: Option<ButtonEnabledHandle>,
    rect: Rect,
    appearance: AppearanceHandle,
}

impl ActionIcon {
    fn new(
        icon: &'static IconDefinition,
        enabled: Option<ButtonEnabledHandle>,
        appearance: AppearanceHandle,
    ) -> Self {
        Self {
            icon,
            enabled,
            rect: Rect::new_empty(),
            appearance,
        }
    }

    fn is_enabled(&self) -> bool {
        self.enabled.as_ref().is_none_or(ButtonEnabledHandle::get)
    }
}

impl Widget<LayoutEditorAction> for ActionIcon {
    fn handle_event(&mut self, _event: WidgetEvent<'_>) -> WidgetUpdate<LayoutEditorAction> {
        WidgetUpdate::none()
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: ACTION_ICON_SIZE,
            height: ACTION_ICON_SIZE,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        let appearance = self.appearance.get();
        let mut icon = IconWidget::from_definition(self.icon)
            .expect("layout editor icon definition should be valid")
            .with_style(IconStyle {
                size: ACTION_ICON_SIZE,
                color: if self.is_enabled() {
                    appearance.text_color()
                } else {
                    appearance.button_disabled_text_color()
                },
                stroke_width: ACTION_ICON_STROKE_WIDTH,
                absolute_stroke_width: true,
            });
        <IconWidget as Widget<LayoutEditorAction>>::layout(&mut icon, fonts, self.rect)?;
        <IconWidget as Widget<LayoutEditorAction>>::draw(&mut icon, canvas, fonts, false)
    }
}

fn icon_button(
    action: LayoutEditorAction,
    icon: &'static IconDefinition,
    captured: Appearance,
    appearance: AppearanceHandle,
) -> ButtonWidget<LayoutEditorAction> {
    ButtonWidget::with_style(action, captured.icon_button_style())
        .with_content(ActionIcon::new(icon, None, appearance))
}

fn enabled_icon_button(
    action: LayoutEditorAction,
    icon: &'static IconDefinition,
    enabled: ButtonEnabledHandle,
    captured: Appearance,
    appearance: AppearanceHandle,
) -> ButtonWidget<LayoutEditorAction> {
    ButtonWidget::with_style(action, captured.icon_button_style())
        .with_enabled_handle(enabled.clone())
        .with_content(ActionIcon::new(icon, Some(enabled), appearance))
}
