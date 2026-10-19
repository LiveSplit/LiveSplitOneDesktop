//! Font setting-row construction using the common labeled option-row helper.
//!
//! Enumerate only the caller's supplied font manager at construction; the font
//! controller owns normalization, retained choices and subsequent value extraction.
//! The caller supplies language and apply messages. Preserve optional font visibility
//! and control order so toggling the override retains the same behavior.

use super::super::font::FontBinding;
use super::super::{
    Column, DropdownWidget, Flexible, Label, Lang, Row, SettingBinding, SettingsFont,
    ToggleVisibility, ToggleWidget, VerticalAlign, tr,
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
    let control = FontBinding::new(
        value,
        fonts
            .into_iter()
            .flat_map(|fonts| fonts.manager().family_names()),
        lang,
    );

    let mut details = Column::new().spacing(8.0);
    // Keep the original child order and nesting so shared construction does not
    // add focus stops or change the label/control widths of individual options.
    for (label, handle) in [
        (Label::Style, &control.style),
        (Label::Weight, &control.weight),
        (Label::Stretch, &control.stretch),
    ] {
        details = details.push(font_option_row(
            row,
            tr(label, lang),
            DropdownWidget::new_with_style(
                handle.clone(),
                tr(Label::SelectOption, lang),
                row.appearance.dropdown_style(),
                row.popups,
            ),
        ));
    }

    let family_row = Row::new()
        .spacing(8.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Flexible::new(
                ToggleWidget::<Message>::new_with_style(
                    "",
                    control.enabled.clone(),
                    row.appearance.toggle_style(),
                )
                .with_message(apply_message),
            )
            .shrink(0.0)
            .min_width(56.0),
        )
        .push(ToggleVisibility::new(
            Flexible::new(DropdownWidget::new_with_style(
                control.family.clone(),
                tr(Label::FontFamilyPlaceholder, lang),
                row.appearance.dropdown_style(),
                row.popups,
            ))
            .grow(1.0),
            control.enabled.clone(),
        ));

    let value = Column::new()
        .spacing(8.0)
        .push(family_row)
        .push(ToggleVisibility::new(
            Flexible::new(details).grow(1.0),
            control.enabled.clone(),
        ));

    (
        row.widgets(setting_value_cell(value)),
        Some(SettingBinding::Font {
            index: row.index,
            control,
        }),
    )
}
