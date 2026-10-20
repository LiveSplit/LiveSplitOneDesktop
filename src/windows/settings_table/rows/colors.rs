//! Color, gradient and layout-background control-tree construction.
//!
//! Controllers own retained handles, conversion and validation; the row owns only
//! composition and visibility. Callers supply language, appearance and messages.
//! Variant tables preserve each family's ordering, labels and visible controls;
//! hidden controls remain mounted so editing one variant does not erase another.

use super::{
    super::{
        AppearanceHandle, ColorPickerHandle, Column, DropdownSelectionVisibility, Flexible,
        ImageId, ImageSelectButtonWidget, Label, Lang, Row, SettingBinding, SettingsColor,
        SettingsDeltaGradient, SettingsGradient, SettingsLayoutBackground, SettingsListGradient,
        SettingsPanelMessages, TextInputWidget, ToggleHandle, ToggleVisibility, ToggleWidget,
        VerticalAlign,
        background::{
            DeltaGradientSettingKind, GradientSettingKind, LayoutBackgroundSettingKind,
            ListGradientSettingKind, color_value_from_settings_color,
        },
        gradient::{GradientBinding, GradientControls},
        layout_background::LayoutBackgroundBinding,
        tr,
    },
    SettingRow, SettingRowWidgets, dropdown_only_variant, dropdown_trailing_variant,
    font_option_row, setting_value_cell,
};

// Logical-pixel gaps preserve the established color-pair and image detail rows.
const COLOR_PAIR_GAP: f32 = 10.0;
const IMAGE_OPTION_GAP: f32 = 6.0;
const IMAGE_SECTION_GAP: f32 = 8.0;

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

pub(super) fn build_gradient_row<Message: 'static>(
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

pub(super) fn build_list_gradient_row<Message: 'static>(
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

pub(super) fn build_delta_gradient_row<Message: 'static>(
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

pub(super) fn build_layout_background_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: SettingsLayoutBackground<ImageId>,
    lang: Lang,
    appearance: &AppearanceHandle,
    messages: SettingsPanelMessages<Message>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let control = LayoutBackgroundBinding::new(value, lang, row.appearance);
    let top_row = gradient_variant_rows(row, lang, &control.colors, &BACKGROUND_VARIANTS).push(
        dropdown_trailing_variant(
            row,
            lang,
            control.colors.kind.clone(),
            IMAGE_VARIANT,
            ImageSelectButtonWidget::new(control.image.clone(), lang, appearance.clone(), messages),
        ),
    );
    let image_controls = Column::new()
        .spacing(IMAGE_OPTION_GAP)
        .push(font_option_row(
            row,
            tr(Label::Brightness, lang),
            TextInputWidget::new(control.brightness.clone(), row.popups),
        ))
        .push(font_option_row(
            row,
            tr(Label::Opacity, lang),
            TextInputWidget::new(control.opacity.clone(), row.popups),
        ))
        .push(font_option_row(
            row,
            tr(Label::Blur, lang),
            TextInputWidget::new(control.blur.clone(), row.popups),
        ));
    let widgets = Column::new().spacing(IMAGE_SECTION_GAP).push(top_row).push(
        DropdownSelectionVisibility::new(
            image_controls,
            control.colors.kind.clone(),
            IMAGE_VARIANT,
        ),
    );
    (
        row.widgets(setting_value_cell(widgets)),
        Some(SettingBinding::LayoutBackground {
            index: row.index,
            control,
        }),
    )
}

pub(super) fn build_color_row<Message: Clone + 'static>(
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
                ToggleWidget::<Message>::new_with_style(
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
