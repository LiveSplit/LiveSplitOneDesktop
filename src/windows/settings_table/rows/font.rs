//! Font setting-row construction using the common labeled option-row helper.
//!
//! Enumerate only the caller's supplied font manager at construction; the font
//! controller owns normalization, retained choices and subsequent value extraction.
//! The caller supplies language and apply messages. Preserve optional font visibility
//! and control order so toggling the override retains the same behavior.

use crate::windows::settings_table::{
    Appearance, AppearanceHandle, Column, Dropdown, Label, Lang, Row, SettingBinding, SettingsFont,
    Toggle, ToggleVisibility, VerticalAlign,
    font::FontBinding,
    rows::{
        SettingRow, SettingRowWidgets,
        editor_popup::{self, Caption, EditorButton},
        option_row, setting_value_cell,
    },
    tr,
};
use livesplit_gui::{FontContext, PopupCommandProducer, PopupPanel};

pub fn build_font_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<&SettingsFont>,
    apply_message: Message,
    lang: Lang,
    fonts: Option<&FontContext>,
    live: &AppearanceHandle,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let control = FontBinding::new(
        value,
        fonts
            .into_iter()
            .flat_map(|fonts| fonts.manager().family_names()),
        lang,
    );

    let model = control.clone();
    let popups = row.controls.popups.clone();
    let apply = apply_message.clone();
    let edit = EditorButton::new(
        row.label,
        live,
        &row.controls.popups,
        move |appearance| font_form(&model, appearance, lang, &popups),
        move |action| (action == editor_popup::EDITED).then(|| apply.clone()),
    );
    let value = Row::new()
        .spacing(8.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Toggle::<Message>::new_with_style(
                "",
                control.enabled.clone(),
                row.appearance.toggle_style(),
            )
            .with_accessibility_label(row.label)
            .with_message(apply_message),
        )
        .push(ToggleVisibility::new(edit, control.enabled.clone()));

    (
        row.widgets(setting_value_cell(value)),
        Some(SettingBinding::Font {
            index: row.index,
            control,
        }),
    )
}

/// The family list and all three variants retain their selections when the
/// panel closes. Only changed selections ask the owning editor to apply.
pub fn font_form(
    model: &FontBinding,
    appearance: Appearance,
    lang: Lang,
    popups: &PopupCommandProducer,
) -> PopupPanel<Caption> {
    let mut content = Column::new().spacing(8.0);
    let handles = [
        model.family.clone(),
        model.style.clone(),
        model.weight.clone(),
        model.stretch.clone(),
    ];
    for (label, handle) in [
        Label::FontFamilyPlaceholder,
        Label::Style,
        Label::Weight,
        Label::Stretch,
    ]
    .into_iter()
    .zip(&handles)
    {
        let label = tr(label, lang);
        content = content.push(option_row(
            appearance,
            label,
            Dropdown::new_with_style(handle.clone(), label, appearance.dropdown_style(), popups)
                .with_accessibility_label(label),
        ));
    }
    let indices = move || handles.each_ref().map(|handle| handle.selected_index());
    let mut previous = indices();
    editor_popup::form(content, appearance, move || {
        let next = indices();
        std::mem::replace(&mut previous, next) != next
    })
}
