//! Color, gradient and layout-background control-tree construction.
//!
//! Controllers own retained handles, conversion and validation; the row owns only
//! composition and visibility. Callers supply language, appearance and messages.
//! Variant tables preserve each family's ordering, labels and visible controls;
//! hidden controls remain mounted so editing one variant does not erase another.

use crate::{
    localization::text_input_action_labels,
    windows::{
        EditorControls,
        settings_table::{
            Appearance, AppearanceHandle, ColorPickerHandle, Column, Flexible, ImageId,
            ImageSelectButtonHandle, Label, Lang, Row, SettingBinding, SettingTextChrome,
            SettingsColor, SettingsDeltaGradient, SettingsGradient, SettingsLayoutBackground,
            SettingsListGradient, SettingsPanelMessages, TextInputHandle, Toggle, ToggleHandle,
            ToggleVisibility, VerticalAlign,
            background::{
                DeltaGradientSettingKind, GradientSettingKind, LayoutBackgroundSettingKind,
                ListGradientSettingKind, color_value_from_settings_color, parse_percentage_text,
            },
            gradient::{GradientBinding, GradientControls},
            layout_background::LayoutBackgroundBinding,
            rows::{
                SettingRow, SettingRowWidgets, dropdown_only_variant, dropdown_trailing_variant,
                editor_popup::{self, Caption, EditorButton},
                option_row, setting_value_cell,
            },
            tr,
        },
    },
};
use livesplit_gui::{PopupPanel, widgets::Button};

// Logical-pixel gaps preserve the established color-pair and image detail rows.
const COLOR_PAIR_GAP: f32 = 10.0;
const IMAGE_OPTION_GAP: f32 = 6.0;

struct GradientRowVariants {
    dropdown_only: &'static [usize],
    single_color: &'static [usize],
    color_pair: &'static [usize],
    primary_label: Label,
    secondary_label: Label,
}

const GRADIENT_VARIANTS: GradientRowVariants = GradientRowVariants {
    dropdown_only: &[GradientSettingKind::Transparent.index()],
    single_color: &[GradientSettingKind::Plain.index()],
    color_pair: &[
        GradientSettingKind::Vertical.index(),
        GradientSettingKind::Horizontal.index(),
    ],
    primary_label: Label::GradientColor,
    secondary_label: Label::GradientSecondaryColor,
};
const LIST_GRADIENT_VARIANTS: GradientRowVariants = GradientRowVariants {
    dropdown_only: &[ListGradientSettingKind::Transparent.index()],
    single_color: &[ListGradientSettingKind::Plain.index()],
    color_pair: &[
        ListGradientSettingKind::Vertical.index(),
        ListGradientSettingKind::Horizontal.index(),
        ListGradientSettingKind::Alternating.index(),
    ],
    primary_label: Label::ListGradientPrimaryColor,
    secondary_label: Label::ListGradientSecondaryColor,
};
const DELTA_GRADIENT_VARIANTS: GradientRowVariants = GradientRowVariants {
    dropdown_only: &[
        DeltaGradientSettingKind::Transparent.index(),
        DeltaGradientSettingKind::DeltaPlain.index(),
        DeltaGradientSettingKind::DeltaVertical.index(),
        DeltaGradientSettingKind::DeltaHorizontal.index(),
    ],
    single_color: &[DeltaGradientSettingKind::Plain.index()],
    color_pair: &[
        DeltaGradientSettingKind::Vertical.index(),
        DeltaGradientSettingKind::Horizontal.index(),
    ],
    primary_label: Label::DeltaGradientPrimaryColor,
    secondary_label: Label::DeltaGradientSecondaryColor,
};
const BACKGROUND_VARIANTS: GradientRowVariants = GradientRowVariants {
    dropdown_only: &[LayoutBackgroundSettingKind::Transparent.index()],
    single_color: &[LayoutBackgroundSettingKind::Plain.index()],
    color_pair: &[
        LayoutBackgroundSettingKind::Vertical.index(),
        LayoutBackgroundSettingKind::Horizontal.index(),
    ],
    primary_label: Label::BackgroundPrimaryColor,
    secondary_label: Label::BackgroundSecondaryColor,
};
const IMAGE_VARIANT: &[usize] = &[LayoutBackgroundSettingKind::Image.index()];

fn gradient_variant_rows<Message: 'static>(
    row: SettingRow<'_>,
    lang: Lang,
    controls: &GradientControls,
    variants: &GradientRowVariants,
) -> Column<Message> {
    // Keep the same three retained subtrees and their order. Sharing composition
    // must not add a wrapper or replace controls when the dropdown changes: both
    // accessibility paths and focus navigation depend on the existing tree.
    Column::new()
        .spacing(0.0)
        .push(dropdown_only_variant(
            row,
            lang,
            controls.kind.clone(),
            variants.dropdown_only,
        ))
        .push(dropdown_trailing_variant(
            row,
            lang,
            controls.kind.clone(),
            variants.single_color,
            row.color_picker(controls.primary.clone(), tr(variants.primary_label, lang)),
        ))
        .push(dropdown_trailing_variant(
            row,
            lang,
            controls.kind.clone(),
            variants.color_pair,
            Row::new()
                .spacing(COLOR_PAIR_GAP)
                .vertical_align(VerticalAlign::Center)
                .push(row.color_picker(controls.primary.clone(), tr(variants.primary_label, lang)))
                .push(row.color_picker(
                    controls.secondary.clone(),
                    tr(variants.secondary_label, lang),
                )),
        ))
}

fn build_gradient<Message: 'static>(
    row: SettingRow<'_>,
    control: GradientBinding,
    variants: &GradientRowVariants,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let widgets = gradient_variant_rows(row, lang, &control.controls, variants);
    (
        row.widgets(setting_value_cell(widgets)),
        Some(SettingBinding::Gradient {
            index: row.index,
            control,
        }),
    )
}

pub fn build_gradient_row<Message: 'static>(
    row: SettingRow<'_>,
    value: SettingsGradient,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    build_gradient(
        row,
        GradientBinding::gradient(value, lang),
        &GRADIENT_VARIANTS,
        lang,
    )
}

pub fn build_list_gradient_row<Message: 'static>(
    row: SettingRow<'_>,
    value: SettingsListGradient,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    build_gradient(
        row,
        GradientBinding::list(value, lang),
        &LIST_GRADIENT_VARIANTS,
        lang,
    )
}

pub fn build_delta_gradient_row<Message: 'static>(
    row: SettingRow<'_>,
    value: SettingsDeltaGradient,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    build_gradient(
        row,
        GradientBinding::delta(value, lang),
        &DELTA_GRADIENT_VARIANTS,
        lang,
    )
}

pub fn build_layout_background_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: SettingsLayoutBackground<ImageId>,
    lang: Lang,
    appearance: &AppearanceHandle,
    messages: SettingsPanelMessages<Message>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let control = LayoutBackgroundBinding::new(value, lang, row.appearance);

    let image = control.image.clone();
    let fields = [
        control.brightness.clone(),
        control.opacity.clone(),
        control.blur.clone(),
    ];
    let controls = row.controls.clone();
    let chosen = image.clone();
    let edit = EditorButton::new(
        row.label,
        appearance,
        &row.controls.popups,
        move |appearance| image_form(&image, &fields, appearance, lang, &controls),
        move |action| match action {
            editor_popup::EDITED => Some(messages.apply.clone()),
            editor_popup::BROWSE => Some((messages.choose_image)(chosen.clone())),
            _ => None,
        },
    );
    let widgets = gradient_variant_rows(row, lang, &control.colors, &BACKGROUND_VARIANTS).push(
        dropdown_trailing_variant(row, lang, control.colors.kind.clone(), IMAGE_VARIANT, edit),
    );

    (
        row.widgets(setting_value_cell(widgets)),
        Some(SettingBinding::LayoutBackground {
            index: row.index,
            control,
        }),
    )
}

/// Browsing uses the existing owner/row file workflow. Keeping the text
/// handles with the row also preserves all three drafts across file selection.
pub fn image_form(
    image: &ImageSelectButtonHandle,
    fields: &[TextInputHandle<SettingTextChrome>; 3],
    appearance: Appearance,
    lang: Lang,
    controls: &EditorControls,
) -> PopupPanel<Caption> {
    let caption = if image.image_id().is_empty() {
        Label::ChooseImage
    } else {
        Label::ChangeImage
    };
    let mut content = Column::new().spacing(IMAGE_OPTION_GAP).push(
        Button::with_style(Caption(tr(caption, lang)), appearance.dialog_button_style())
            .wrap_label(),
    );
    for (label, field) in [Label::Brightness, Label::Opacity, Label::Blur]
        .into_iter()
        .zip(fields)
    {
        content = content.push(option_row(
            appearance,
            tr(label, lang),
            controls
                .input(field.clone())
                .with_action_tooltips(text_input_action_labels(lang), appearance.tooltip_style()),
        ));
    }
    let fields = fields.clone();
    // Compare parsed values in place. Hover, caret movement and a different
    // spelling of the same percentage do not need another layout preview.
    let percentages = move || {
        fields
            .each_ref()
            .map(|field| field.with_field_mut(|field| parse_percentage_text(field.input.text())))
    };
    let mut previous = percentages();
    editor_popup::form(content, appearance, move || {
        let next = percentages();
        std::mem::replace(&mut previous, next) != next
    })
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
