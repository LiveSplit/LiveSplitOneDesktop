//! Assemble the font value button and its chooser. The binding owns both
//! the active mode and the custom draft for the lifetime of the row.

mod button;
pub mod preview;

use crate::{
    layout::fonts as layout_fonts,
    localization::Label,
    ui::settings_table::{
        SettingControl,
        bindings::font::FontBinding,
        rows::{
            SettingRow, SettingRowWidgets,
            editor_popup::{self, EditorButton},
            font::{
                button::{Face, FontValue},
                preview::FontPreview,
            },
            setting_value_cell,
        },
        tr,
    },
};
use livesplit_core::{Lang, settings::Font as SettingsFont};
use livesplit_gui::{
    FontContext, PopupCommandProducer, PopupPanel, PopupValue,
    graphics::Color,
    theme::{Appearance, AppearanceHandle},
    widgets::{Card, CardStyle, Column, Dropdown, Insets, SegmentedControl},
};
pub fn build_font_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<&SettingsFont>,
    apply_message: Message,
    lang: Lang,
    fonts: Option<&FontContext>,
    live: &AppearanceHandle,
) -> (SettingRowWidgets<Message>, Option<SettingControl>) {
    let control = FontBinding::new(
        value,
        fonts.into_iter().flat_map(layout_fonts::families),
        lang,
    );

    let model = control.clone();
    let fonts = fonts.cloned();
    let popups = row.controls.popups.clone();
    let value = FontValue::new(row.label, control.clone(), lang);
    let mut face = Face::default();
    let button = EditorButton::new(
        value,
        live,
        &row.controls.popups,
        None,
        move |value, canvas, fonts, appearance, props| {
            face.draw(value, canvas, fonts, appearance, props)
        },
        move |appearance| font_form(&model, appearance, lang, &popups, fonts.as_ref()),
        move |action| {
            (action == PopupValue::Custom(editor_popup::EDITED)).then(|| apply_message.clone())
        },
    );

    (
        row.widgets(setting_value_cell(button)),
        Some(SettingControl::Font { control }),
    )
}

/// The family list and all three variants retain their selections when the
/// panel closes. Only changed selections ask the owning editor to apply.
pub fn font_form(
    model: &FontBinding,
    appearance: Appearance,
    lang: Lang,
    popups: &PopupCommandProducer,
    fonts: Option<&FontContext>,
) -> PopupPanel<()> {
    let selection = model.clone();
    let fonts = fonts.cloned();
    let refresh = move |model: &FontBinding| {
        if let Some(fonts) = &fonts {
            let family = model
                .family
                .selected_text()
                .and_then(|name| fonts.match_family(&name));
            model.describe_faces(family, lang);
        }
    };
    refresh(model);
    let mut family = model.family.selected_index();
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
            // Enumerate only on a family change, never during painting or while
            // navigating weights, styles and stretches in the same family.
            let next_family = selection.family.selected_index();
            if family != next_family {
                family = next_family;
                refresh(&selection);
            }
            let next = selection.selection_key();
            std::mem::replace(&mut previous, next) != next
        },
    )
}
