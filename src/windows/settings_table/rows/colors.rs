//! Swatch openers for color and fill rows. Models outlive the anchored
//! editor and embedding windows own application and file chooser messages.

use crate::windows::settings_table::{
    AppearanceHandle, ColorPickerHandle, Flexible, ImageCache, ImageId, Row, SettingBinding,
    SettingsColor, SettingsLayoutBackground, SettingsPanelMessages, Toggle, ToggleHandle,
    ToggleVisibility, VerticalAlign,
    background::color_value_from_settings_color,
    gradient::GradientBinding,
    layout_background::LayoutBackgroundBinding,
    rows::{
        SettingRow, SettingRowWidgets, editor_popup,
        fill_editor::{self, FillEditor},
        setting_value_cell,
    },
};

pub fn build_gradient_row<M: Clone + 'static>(
    row: SettingRow<'_>,
    control: GradientBinding,
    appearance: &AppearanceHandle,
    apply: M,
) -> (SettingRowWidgets<M>, Option<SettingBinding>) {
    let editor = FillEditor::colors(&control.controls);
    let button = fill_editor::button(row, appearance, editor, None, move |action| {
        (action == editor_popup::EDITED).then(|| apply.clone())
    });
    (
        row.widgets(setting_value_cell(button)),
        Some(SettingBinding::Gradient {
            index: row.index,
            control,
        }),
    )
}

pub fn build_layout_background_row<M: Clone + 'static>(
    row: SettingRow<'_>,
    value: SettingsLayoutBackground<ImageId>,
    appearance: &AppearanceHandle,
    images: Option<&ImageCache>,
    messages: SettingsPanelMessages<M>,
) -> (SettingRowWidgets<M>, Option<SettingBinding>) {
    let control = LayoutBackgroundBinding::new(value);
    let chosen = control.image.clone();
    let saved = images
        .and_then(|cache| cache.lookup(&chosen.image_id()))
        .cloned();
    let editor = FillEditor::background(&control, saved);
    let button = fill_editor::button(
        row,
        appearance,
        editor,
        Some(control.return_to.clone()),
        move |action| match action {
            editor_popup::EDITED => Some(messages.apply.clone()),
            editor_popup::BROWSE => Some((messages.choose_image)(chosen.clone())),
            _ => None,
        },
    );
    (
        row.widgets(setting_value_cell(button)),
        Some(SettingBinding::LayoutBackground {
            index: row.index,
            control,
        }),
    )
}

pub fn build_color_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<SettingsColor>,
    optional: bool,
    apply_message: Message,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let color = color_value_from_settings_color(value.unwrap_or_else(SettingsColor::white));
    let handle = ColorPickerHandle::new(color);

    if optional {
        let enabled = ToggleHandle::new(value.is_some());
        let mut control = Row::new()
            .spacing(10.0)
            .vertical_align(VerticalAlign::Center)
            .push(
                Toggle::<Message>::new_with_style(
                    "",
                    enabled.clone(),
                    row.appearance.toggle_style(),
                )
                .with_message(apply_message),
            );

        control = control.push(ToggleVisibility::new(
            Flexible::new(row.color_picker(handle.clone(), row.label)).grow(1.0),
            enabled.clone(),
        ));
        (
            row.widgets(setting_value_cell(control)),
            Some(SettingBinding::OptionalColor {
                index: row.index,
                enabled,
                handle,
            }),
        )
    } else {
        (
            row.widgets(setting_value_cell(
                row.color_picker(handle.clone(), row.label),
            )),
            Some(SettingBinding::Color {
                index: row.index,
                handle,
            }),
        )
    }
}
