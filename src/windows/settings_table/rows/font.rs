//! Font setting-row construction using the common labeled option-row helper.
//!
//! Enumerate only the caller's supplied font manager while constructing controls;
//! the font module normalizes names/index mappings and bindings later extract changes.
//! The caller supplies language and apply messages. Preserve optional font visibility
//! and control order so toggling the override retains the same behavior.

use super::super::font::{
    font_family_dropdown_items, font_stretch_index, font_stretch_labels, font_style_index,
    font_style_labels, font_weight_index, font_weight_labels,
};
use super::super::{
    Column, DropdownHandle, DropdownWidget, Flexible, Label, Lang, Row, SettingBinding,
    SettingsFont, ToggleHandle, ToggleVisibility, ToggleWidget, VerticalAlign, tr,
};
use super::{SettingRow, SettingRowWidgets, font_option_row, setting_value_cell};
use livesplit_gui::FontContext;

pub(super) fn build_font_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<&SettingsFont>,
    apply_message: Message,
    lang: Lang,
    fonts: Option<&FontContext>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let enabled = ToggleHandle::new(value.is_some());
    let font = value.cloned().unwrap_or_default();
    let family_items = font_family_dropdown_items(
        &font.family,
        fonts
            .into_iter()
            .flat_map(|fonts| fonts.manager().family_names()),
    );
    let family = DropdownHandle::new(
        family_items.iter().cloned(),
        (!font.family.is_empty())
            .then(|| family_items.iter().position(|item| item == &font.family))
            .flatten(),
    );
    let style = DropdownHandle::new(font_style_labels(lang), Some(font_style_index(font.style)));
    let weight = DropdownHandle::new(
        font_weight_labels(lang),
        Some(font_weight_index(font.weight)),
    );
    let stretch = DropdownHandle::new(
        font_stretch_labels(lang),
        Some(font_stretch_index(font.stretch)),
    );

    let details = Column::new()
        .spacing(8.0)
        .push(font_option_row(
            row,
            tr(Label::Style, lang),
            DropdownWidget::new_with_style(
                style.clone(),
                tr(Label::SelectOption, lang),
                row.appearance.dropdown_style(),
                row.popups,
            ),
        ))
        .push(font_option_row(
            row,
            tr(Label::Weight, lang),
            DropdownWidget::new_with_style(
                weight.clone(),
                tr(Label::SelectOption, lang),
                row.appearance.dropdown_style(),
                row.popups,
            ),
        ))
        .push(font_option_row(
            row,
            tr(Label::Stretch, lang),
            DropdownWidget::new_with_style(
                stretch.clone(),
                tr(Label::SelectOption, lang),
                row.appearance.dropdown_style(),
                row.popups,
            ),
        ));

    let family_row = Row::new()
        .spacing(8.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Flexible::new(
                ToggleWidget::<Message>::new_with_style(
                    "",
                    enabled.clone(),
                    row.appearance.toggle_style(),
                )
                .with_message(apply_message),
            )
            .shrink(0.0)
            .min_width(56.0),
        )
        .push(ToggleVisibility::new(
            Flexible::new(DropdownWidget::new_with_style(
                family.clone(),
                tr(Label::FontFamilyPlaceholder, lang),
                row.appearance.dropdown_style(),
                row.popups,
            ))
            .grow(1.0),
            enabled.clone(),
        ));

    let control = Column::new()
        .spacing(8.0)
        .push(family_row)
        .push(ToggleVisibility::new(
            Flexible::new(details).grow(1.0),
            enabled.clone(),
        ));

    (
        row.widgets(setting_value_cell(control)),
        Some(SettingBinding::Font {
            index: row.index,
            enabled,
            family,
            style,
            weight,
            stretch,
        }),
    )
}
