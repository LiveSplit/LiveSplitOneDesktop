//! Owns the existing editor shell, action rail, component list and decorative icons.
//! Synchronization and editor mutations stay outside these widgets. Callers provide
//! UI-thread handles and actions whose labels use application localization.
//! Cached chrome uses one construction snapshot; icon contents retain read-only
//! appearance readers and never rebuild controls or publish preferences.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::{TRASH_ICON, editor_tabbed_panel, scroll_shell},
        windows::editors::layout::{
            ActionRailHandles, LayoutEditorAction, LayoutEditorCommand,
            menu::ADD_COMPONENT_MENU_WIDTH,
        },
    },
};
use livesplit_gui::{
    icons::{ARROW_DOWN_ICON, ARROW_UP_ICON, COPY_ICON, PLUS_ICON},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Button, ButtonData, ButtonEnabledHandle, Column, Flexible, IconDefinition,
        IconStyle, Landmark, Row, ScrollPanel, SegmentedControlHandle, SelectableList,
        SelectableListHandle, Slot, SlotHandle, VerticalAlign,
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
    settings_panel: SlotHandle<LayoutEditorAction>,
    language: LanguageHandle,
    live_appearance: &AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Row<LayoutEditorAction> {
    let appearance = live_appearance.get();
    let selected_component_label = resolve(Label::Component, language.get());
    let reorder_language = language.clone();
    Row::new()
        .spacing(16.0)
        .vertical_align(VerticalAlign::Start)
        .push(
            Flexible::new(Landmark::region(
                resolve(Label::EditorActions, language.get()),
                resolve(Label::RegionLandmarkType, language.get()),
                editor_action_rail(buttons, language, appearance, live_appearance, popups),
            ))
            .shrink(0.0),
        )
        .push(
            Flexible::new(Landmark::main(
                Column::new()
                    .spacing(16.0)
                    .push(
                        SelectableList::new_with_style(
                            component_list,
                            appearance.selectable_list_style(),
                        )
                        .with_accessibility_label(selected_component_label)
                        .with_reorder_message(move |index| {
                            LayoutEditorAction::new(
                                LayoutEditorCommand::MoveComponentTo(index),
                                reorder_language.clone(),
                            )
                        }),
                    )
                    .push(editor_tabbed_panel(
                        settings_tab,
                        Slot::new(settings_panel),
                        appearance,
                    )),
            ))
            .grow(1.0),
        )
}

fn editor_action_rail(
    buttons: ActionRailHandles,
    language: LanguageHandle,
    appearance: Appearance,
    live_appearance: &AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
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
                popups,
            )
            .with_menu(
                buttons.add_menu.clone(),
                buttons.add_source.clone(),
                ADD_COMPONENT_MENU_WIDTH,
            ),
        )
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::RemoveComponent, language.clone()),
            &TRASH_ICON,
            buttons.remove,
            appearance,
            live_appearance.clone(),
            popups,
        ))
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::DuplicateComponent, language.clone()),
            &COPY_ICON,
            buttons.duplicate,
            appearance,
            live_appearance.clone(),
            popups,
        ))
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::MoveComponentUp, language.clone()),
            &ARROW_UP_ICON,
            buttons.move_up,
            appearance,
            live_appearance.clone(),
            popups,
        ))
        .push(enabled_icon_button(
            LayoutEditorAction::new(LayoutEditorCommand::MoveComponentDown, language),
            &ARROW_DOWN_ICON,
            buttons.move_down,
            appearance,
            live_appearance.clone(),
            popups,
        ))
}

pub fn layout_editor_root(
    action_buttons: ActionRailHandles,
    component_list: SelectableListHandle,
    settings_tab: SegmentedControlHandle,
    settings_panel: SlotHandle<LayoutEditorAction>,
    language: LanguageHandle,
    appearance: AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Column<LayoutEditorAction> {
    // Build the shell from the same appearance as its controls. The caller
    // retains the selection and restores focus when replacing this tree.
    let captured = appearance.get();
    let scroll = action_buttons.scroll.clone();
    scroll_shell(
        ScrollPanel::new(
            captured.dialog_scroll_style(),
            action_rail_and_settings(
                action_buttons,
                component_list,
                settings_tab,
                settings_panel,
                language.clone(),
                &appearance,
                popups,
            ),
        )
        .with_position(scroll),
        LayoutEditorAction::new(LayoutEditorCommand::ConfirmClose, language.clone()),
        LayoutEditorAction::new(LayoutEditorCommand::CancelClose, language),
        captured,
    )
}

fn icon_button(
    action: LayoutEditorAction,
    icon: &'static IconDefinition,
    captured: Appearance,
    appearance: AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> ActionButton<LayoutEditorAction> {
    ActionButton::new(
        Button::with_style(action, captured.icon_button_style()),
        ButtonData::label,
        captured.tooltip_style(),
        popups,
    )
    .with_icon(icon, move |state, enabled| {
        let appearance = appearance.get();
        IconStyle {
            size: ACTION_ICON_SIZE,
            color: state.text_color(&appearance.icon_button_style().colors, enabled),
            stroke_width: ACTION_ICON_STROKE_WIDTH,
            absolute_stroke_width: true,
            ..IconStyle::default()
        }
    })
    .expect("layout-editor action icons have valid static vector definitions")
}

fn enabled_icon_button(
    action: LayoutEditorAction,
    icon: &'static IconDefinition,
    enabled: ButtonEnabledHandle,
    captured: Appearance,
    appearance: AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> ActionButton<LayoutEditorAction> {
    icon_button(action, icon, captured, appearance, popups).with_enabled_handle(enabled)
}
