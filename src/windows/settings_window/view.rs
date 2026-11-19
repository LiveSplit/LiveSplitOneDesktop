//! Settings panel construction and localized view inputs.
//!
//! Preview selection, control synchronization and persistence stay with the window
//! and application. Builders capture caller-supplied language, appearance and
//! popup producers; the startup renderer baseline stays distinct from its toggle.

use crate::{
    localization::{Label, resolve},
    platform::capabilities,
    windows::{
        editor_common::editor_shell,
        settings_table::ToggleVisibility,
        settings_window::{SettingsWindowAction, ThemePreference},
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    theme::{Appearance, FONT_SIZE_HEADING},
    widgets::{
        Align, Button, Column, Dropdown, DropdownHandle, HorizontalAlign, Slot, SlotHandle, Spacer,
        Table, TextBlock, Toggle, ToggleHandle, Tooltip, VerticalAlign, Widget,
    },
};
use std::num::NonZeroUsize;

pub fn settings_window_root(
    lang: Lang,
    settings_panel: SlotHandle<SettingsWindowAction>,
    appearance: Appearance,
) -> Column<SettingsWindowAction> {
    editor_shell(
        Slot::new(settings_panel),
        SettingsWindowAction::ConfirmClose(lang),
        SettingsWindowAction::CancelClose(lang),
        appearance,
    )
}

pub fn build_settings_sections(
    lang: Lang,
    general_panel: Table<SettingsWindowAction>,
    hotkeys_panel: impl Widget<SettingsWindowAction> + 'static,
    the_run_panel: Column<SettingsWindowAction>,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Column<SettingsWindowAction> {
    Column::new()
        .spacing(0.0)
        .push(section(
            section_heading(resolve(Label::GeneralHeading, lang), appearance),
            general_panel,
        ))
        .push(Spacer::new(18.0))
        .push(section(
            section_heading(resolve(Label::HotkeysHeading, lang), appearance),
            hotkeys_panel,
        ))
        .push(Spacer::new(18.0))
        .push(section(
            // The overview belongs to the section; the key row has its own
            // instructions so neither tooltip has to explain both concepts.
            Tooltip::new_with_style(
                section_heading(resolve(Label::TheRunGgIntegration, lang), appearance),
                resolve(Label::TheRunGgIntegrationDescription, lang),
                appearance.tooltip_style(),
                popups,
            ),
            the_run_panel,
        ))
}

fn section<Message: 'static, W>(
    heading: impl Widget<Message> + 'static,
    content: W,
) -> Column<Message>
where
    W: Widget<Message> + 'static,
{
    Column::new()
        .spacing(0.0)
        .push(heading)
        .push(Spacer::new(14.0))
        .push(content)
}

fn section_heading<Message: 'static>(text: &str, appearance: Appearance) -> Align<Message> {
    Align::new(
        TextBlock::new(text, appearance.heading_text_style(FONT_SIZE_HEADING))
            .with_heading_level(NonZeroUsize::MIN),
    )
    .vertical(VerticalAlign::Center)
}

/// Construction-only handles for the general panel, in their existing clone order.
/// The window still owns preferences and Apply/Cancel; this view input retains no
/// window, runtime or callbacks. Keep the startup baseline distinct from the toggle.
pub struct GeneralPanelControls {
    pub language: DropdownHandle,
    pub theme: DropdownHandle,
    pub always_on_top: ToggleHandle,
    pub save_on_reset: ToggleHandle,
    pub speedrun_com: ToggleHandle,
    pub hardware_acceleration: ToggleHandle,
    pub startup_hardware_acceleration: bool,
}

pub fn build_general_panel(
    lang: Lang,
    controls: GeneralPanelControls,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Table<SettingsWindowAction> {
    let GeneralPanelControls {
        language,
        theme,
        always_on_top,
        save_on_reset,
        speedrun_com,
        hardware_acceleration,
        startup_hardware_acceleration,
    } = controls;
    let panel = Table::with_style(appearance.table_style())
        .push_row(
            general_label_cell(
                resolve(Label::Language, lang),
                resolve(Label::LanguageDescription, lang),
                appearance,
                popups,
            ),
            Align::new(Dropdown::new_with_style(
                language,
                resolve(Label::SelectOption, lang),
                appearance.dropdown_style(),
                popups,
            ))
            .horizontal(HorizontalAlign::Stretch)
            .vertical(VerticalAlign::Center),
        )
        .push_row(
            general_label_cell(
                resolve(Label::Theme, lang),
                resolve(Label::ThemeDescription, lang),
                appearance,
                popups,
            ),
            Align::new(Dropdown::new_with_style(
                theme,
                resolve(Label::SelectOption, lang),
                appearance.dropdown_style(),
                popups,
            ))
            .horizontal(HorizontalAlign::Stretch)
            .vertical(VerticalAlign::Center),
        )
        .push_row(
            general_label_cell(
                resolve(Label::AlwaysOnTop, lang),
                resolve(Label::AlwaysOnTopDescription, lang),
                appearance,
                popups,
            ),
            Align::new(Toggle::<SettingsWindowAction>::new_with_style(
                "",
                always_on_top,
                appearance.toggle_style(),
            ))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
        )
        .push_row(
            general_label_cell(
                resolve(Label::SaveOnReset, lang),
                resolve(Label::SaveOnResetDescription, lang),
                appearance,
                popups,
            ),
            Align::new(Toggle::<SettingsWindowAction>::new_with_style(
                "",
                save_on_reset,
                appearance.toggle_style(),
            ))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
        );

    let panel = panel.push_row(
        general_label_cell(
            resolve(Label::SpeedrunComIntegration, lang),
            resolve(Label::SpeedrunComIntegrationDescription, lang),
            appearance,
            popups,
        ),
        Align::new(
            Toggle::<SettingsWindowAction>::new_with_style(
                "",
                speedrun_com,
                appearance.toggle_style(),
            )
            .with_accessibility_label(resolve(Label::SpeedrunComIntegration, lang)),
        )
        .horizontal(HorizontalAlign::Center)
        .vertical(VerticalAlign::Center),
    );

    if capabilities::offers_hardware_acceleration_setting() {
        panel.push_row(
            Column::new()
                .spacing(2.0)
                .push(general_label_cell(
                    resolve(Label::HardwareAcceleration, lang),
                    resolve(Label::HardwareAccelerationDescription, lang),
                    appearance,
                    popups,
                ))
                // Read the toggle directly so mouse, keyboard and accessibility
                // changes update the hint without rebuilding the scroll panel or
                // losing focus. Toggling back to the startup choice hides it.
                .push(
                    ToggleVisibility::new(
                        TextBlock::new(
                            resolve(Label::RestartRequired, lang),
                            appearance.muted_text_style(),
                        ),
                        hardware_acceleration.clone(),
                    )
                    .when_value(!startup_hardware_acceleration),
                ),
            Align::new(
                Toggle::<SettingsWindowAction>::new_with_style(
                    "",
                    hardware_acceleration,
                    appearance.toggle_style(),
                )
                .with_accessibility_label(resolve(Label::HardwareAcceleration, lang)),
            )
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
        )
    } else {
        panel
    }
}

pub fn theme_dropdown_items(lang: Lang) -> Vec<String> {
    vec![
        resolve(Label::Automatic, lang).to_owned(),
        resolve(Label::ThemeDarkMode, lang).to_owned(),
        resolve(Label::ThemeLightMode, lang).to_owned(),
    ]
}

pub const fn theme_dropdown_selected_index(theme: ThemePreference) -> usize {
    match theme {
        ThemePreference::Automatic => 0,
        ThemePreference::Dark => 1,
        ThemePreference::Light => 2,
    }
}

pub fn theme_dropdown_value(selected: Option<usize>) -> ThemePreference {
    match selected {
        Some(1) => ThemePreference::Dark,
        Some(2) => ThemePreference::Light,
        _ => ThemePreference::Automatic,
    }
}

pub fn general_label_cell<Message: 'static>(
    label: &str,
    tooltip: &str,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Tooltip<Message> {
    let label = Align::new(TextBlock::new(label, appearance.body_text_style()))
        .vertical(VerticalAlign::Center);
    Tooltip::new_with_style(label, tooltip, appearance.tooltip_style(), popups)
}

/// Empty on unsupported hosts or when hooks exist. The optional body lives in
/// its own slot so explicit permission responses preserve every settings draft.
pub fn hotkey_permission_controls(
    lang: Lang,
    help: Option<Label>,
    appearance: Appearance,
) -> Column<SettingsWindowAction> {
    // Match the section-to-control separation in logical pixels for the note
    // and action, without adding any space when the subpanel is absent.
    const GAP: f32 = 14.0;
    let Some(help) = help else {
        return Column::new();
    };
    Column::new()
        .push(Spacer::new(GAP))
        .push(TextBlock::new(
            resolve(help, lang),
            appearance.muted_text_style(),
        ))
        .push(Spacer::new(GAP))
        .push(
            Align::new(
                Button::with_style(
                    SettingsWindowAction::RequestHotkeyAccess(lang),
                    appearance.button_style(),
                )
                .wrap_label(),
            )
            .horizontal(HorizontalAlign::Start),
        )
}
