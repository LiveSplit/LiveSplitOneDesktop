//! Swatch openers for color and fill rows. Models outlive the anchored
//! editor and embedding windows own application and file chooser messages.

use crate::ui::{
    editor_controls::image_target::ImageTarget,
    settings_table::{
        SettingControl, SettingsPanelMessages,
        fills::{
            color_conversion::color_value_from_settings_color, gradient::GradientBinding,
            layout_background::LayoutBackgroundBinding,
        },
        rows::{
            SettingRow, SettingRowWidgets, editor_popup,
            fill_editor::{self, FillEditor},
            setting_value_cell,
        },
    },
};
use livesplit_core::settings::{
    Color as SettingsColor, ImageCache, ImageId, LayoutBackground as SettingsLayoutBackground,
};
use livesplit_gui::{PopupValue, theme::AppearanceHandle, widgets::ColorPickerHandle};

pub fn build_gradient_row<M: Clone + 'static>(
    row: SettingRow<'_>,
    control: GradientBinding,
    appearance: &AppearanceHandle,
    apply: M,
) -> (SettingRowWidgets<M>, Option<SettingControl>) {
    let editor = FillEditor::colors(&control.controls);
    let button = fill_editor::button(row, appearance, editor, None, move |action| {
        (action == PopupValue::Custom(editor_popup::EDITED)).then(|| apply.clone())
    });
    (
        row.widgets(setting_value_cell(button)),
        Some(SettingControl::Gradient { control }),
    )
}

pub fn build_layout_background_row<M: Clone + 'static>(
    row: SettingRow<'_>,
    value: SettingsLayoutBackground<ImageId>,
    appearance: &AppearanceHandle,
    images: Option<&ImageCache>,
    messages: SettingsPanelMessages<M>,
) -> (SettingRowWidgets<M>, Option<SettingControl>) {
    let control = LayoutBackgroundBinding::new(value);
    let chosen = control.image.clone();
    let saved = images
        .and_then(|cache| cache.lookup(&chosen.image_id()))
        .cloned();
    let drop_image = messages.choose_image.clone();
    let dropped = chosen.clone();
    let editor = FillEditor::background(&control, saved);
    let button = fill_editor::button(
        row,
        appearance,
        editor,
        Some(control.return_to.clone()),
        move |action| match action {
            PopupValue::Custom(editor_popup::EDITED) => Some(messages.apply.clone()),
            PopupValue::Custom(editor_popup::BROWSE) => {
                Some((messages.choose_image)(chosen.clone(), None))
            }
            PopupValue::File(path) => Some((messages.choose_image)(
                chosen.clone(),
                Some(path.to_path_buf()),
            )),
            _ => None,
        },
    );
    let button = ImageTarget::new(button, move |path| {
        drop_image(dropped.clone(), Some(path.to_owned()))
    });
    (
        row.widgets(setting_value_cell(button)),
        Some(SettingControl::LayoutBackground { control }),
    )
}

pub fn build_color_row<M: 'static>(
    row: SettingRow<'_>,
    value: SettingsColor,
) -> (SettingRowWidgets<M>, Option<SettingControl>) {
    let handle = ColorPickerHandle::new(color_value_from_settings_color(value));
    (
        row.widgets(setting_value_cell(
            row.color_picker(handle.clone(), row.label),
        )),
        Some(SettingControl::Color { handle }),
    )
}
