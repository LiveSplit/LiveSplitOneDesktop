//! Assemble the font value button and its chooser. The binding owns both
//! the active mode and the custom draft for the lifetime of the row.

use crate::{
    layout_fonts,
    windows::settings_table::{
        Appearance, AppearanceHandle, Column, Dropdown, Label, Lang, SettingBinding, SettingsFont,
        font::FontBinding,
        rows::{
            SettingRow, SettingRowWidgets,
            editor_popup::{self, Caption, EditorButton},
            font_button::{self, Face, FontValue},
            font_preview::FontPreview,
            setting_value_cell,
        },
        tr,
    },
};
use livesplit_gui::{
    FontContext, PopupCommandProducer, PopupPanel,
    graphics::Color,
    widgets::{ActionButton, Button, ButtonData, Card, CardStyle, Insets, SegmentedControl},
};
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
        fonts.into_iter().flat_map(layout_fonts::families),
        lang,
    );

    let model = control.clone();
    let popups = row.controls.popups.clone();
    let value = FontValue::new(row.label, control.clone(), lang);
    let style = live.clone();
    let action = ActionButton::new(
        Button::with_style(value.clone(), font_button::style(live.get()))
            .with_content(Face::new(value, live)),
        ButtonData::label,
        live.get().tooltip_style(),
        &popups,
    )
    .with_style_reader(move || font_button::style(style.get()));
    let button = EditorButton::from_action(
        action,
        live,
        move |appearance| font_form(&model, appearance, lang, &popups),
        move |action| (action == editor_popup::EDITED).then(|| apply_message.clone()),
    );

    (
        row.widgets(setting_value_cell(button)),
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
    let selection = model.clone();
    let mut previous = model.selection_key();
    editor_popup::form(
        appearance,
        |styles| {
            let grid = editor_popup::options(
                appearance,
                [
                    (Label::FontFamilyPlaceholder, &model.family),
                    (Label::Style, &model.style),
                    (Label::Weight, &model.weight),
                    (Label::Stretch, &model.stretch),
                ]
                .map(|(label, handle)| {
                    let name = tr(label, lang);
                    let selection = model.clone();
                    (
                        name,
                        Dropdown::new_with_style(
                            handle.clone(),
                            name,
                            styles.dropdown(appearance.dropdown_style()),
                            popups,
                        )
                        .with_enabled_reader(move || selection.is_custom())
                        .with_accessibility_label(name),
                    )
                }),
            );
            let preview = Card::with_style(
                FontPreview::new(model.clone(), appearance, lang),
                styles.card(CardStyle {
                    fill: appearance.input_fill_color(),
                    shadow: Color::TRANSPARENT,
                    padding: Insets::all(8.0),
                    ..appearance.card_style()
                }),
            );
            Column::new()
                .spacing(8.0)
                .push(SegmentedControl::new_with_style(
                    model.mode.clone(),
                    styles.segments(appearance.segmented_control_style()),
                ))
                .push(preview)
                .push(grid)
        },
        move || {
            let next = selection.selection_key();
            std::mem::replace(&mut previous, next) != next
        },
    )
}
