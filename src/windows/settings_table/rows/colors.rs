//! Color, gradient and layout-background control-tree construction.
//!
//! Conversion/index policy lives in background; bindings retain handles for later
//! extraction. This module does not load images, apply settings or own dialogs.
//! Caller language and apply messages, variant ordering and visibility-index lists
//! retain their existing semantics; the duplicate-builder FIXME moves with its code.

use super::super::background::{
    DeltaGradientSettingKind, GradientSettingKind, LayoutBackgroundPercentageField,
    LayoutBackgroundSettingKind, ListGradientSettingKind, color_value_from_settings_color,
    delta_gradient_color_handles, gradient_color_handles, layout_background_color_handles,
    layout_background_image_id, layout_background_percentage, list_gradient_color_handles,
};
use super::super::text::setting_text_input_handle;
use super::super::{
    ColorPickerHandle, ColorPickerWidget, Column, DropdownHandle, DropdownSelectionVisibility,
    Flexible, ImageId, ImageSelectButtonHandle, ImageSelectButtonWidget, Label, Lang, Row,
    SettingBinding, SettingsColor, SettingsDeltaGradient, SettingsGradient,
    SettingsLayoutBackground, SettingsListGradient, TextInputWidget, TextSettingKind, ToggleHandle,
    ToggleVisibility, ToggleWidget, VerticalAlign, toggle_style, tr,
};
use super::{
    SettingRowWidgets, dropdown_only_variant, dropdown_trailing_variant, font_option_row,
    setting_row_widgets, setting_value_cell,
};

pub(super) fn build_gradient_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: SettingsGradient,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    // FIXME: The gradient, list-gradient, delta-gradient, and layout-background
    // builders below are structurally the same: one dropdown chooses a variant
    // and optional trailing color/image controls become visible for that
    // variant. Replace this family of hand-written builders with a data-driven
    // "variant + trailing controls" helper so layout, accessibility labels, and
    // visibility rules cannot drift between the four setting types.
    let kind = DropdownHandle::new(
        GradientSettingKind::labels(lang),
        Some(GradientSettingKind::from_gradient(value).index()),
    );
    let (primary, secondary) = gradient_color_handles(value);
    let primary_handle = ColorPickerHandle::new(primary);
    let secondary_handle = ColorPickerHandle::new(secondary);

    let control = Column::new()
        .spacing(0.0)
        .push(dropdown_only_variant(lang, kind.clone(), &[0]))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[1],
            ColorPickerWidget::new(primary_handle.clone(), tr(Label::GradientColor, lang)),
        ))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[2, 3],
            Row::new()
                .spacing(10.0)
                .vertical_align(VerticalAlign::Center)
                .push(ColorPickerWidget::new(
                    primary_handle.clone(),
                    tr(Label::GradientColor, lang),
                ))
                .push(ColorPickerWidget::new(
                    secondary_handle.clone(),
                    tr(Label::GradientSecondaryColor, lang),
                )),
        ));

    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::Gradient {
            index,
            kind,
            primary: primary_handle,
            secondary: secondary_handle,
        }),
    )
}

pub(super) fn build_list_gradient_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: SettingsListGradient,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let kind = DropdownHandle::new(
        ListGradientSettingKind::labels(lang),
        Some(ListGradientSettingKind::from_gradient(value).index()),
    );
    let (primary, secondary) = list_gradient_color_handles(value);
    let primary_handle = ColorPickerHandle::new(primary);
    let secondary_handle = ColorPickerHandle::new(secondary);

    let control = Column::new()
        .spacing(0.0)
        .push(dropdown_only_variant(lang, kind.clone(), &[0]))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[1],
            ColorPickerWidget::new(
                primary_handle.clone(),
                tr(Label::ListGradientPrimaryColor, lang),
            ),
        ))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[2, 3, 4],
            Row::new()
                .spacing(10.0)
                .vertical_align(VerticalAlign::Center)
                .push(ColorPickerWidget::new(
                    primary_handle.clone(),
                    tr(Label::ListGradientPrimaryColor, lang),
                ))
                .push(ColorPickerWidget::new(
                    secondary_handle.clone(),
                    tr(Label::ListGradientSecondaryColor, lang),
                )),
        ));

    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::ListGradient {
            index,
            kind,
            primary: primary_handle,
            secondary: secondary_handle,
        }),
    )
}

pub(super) fn build_delta_gradient_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: SettingsDeltaGradient,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let kind = DropdownHandle::new(
        DeltaGradientSettingKind::labels(lang),
        Some(DeltaGradientSettingKind::from_gradient(value).index()),
    );
    let (primary, secondary) = delta_gradient_color_handles(value);
    let primary_handle = ColorPickerHandle::new(primary);
    let secondary_handle = ColorPickerHandle::new(secondary);

    let control = Column::new()
        .spacing(0.0)
        .push(dropdown_only_variant(lang, kind.clone(), &[0, 4, 5, 6]))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[1],
            ColorPickerWidget::new(
                primary_handle.clone(),
                tr(Label::DeltaGradientPrimaryColor, lang),
            ),
        ))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[2, 3],
            Row::new()
                .spacing(10.0)
                .vertical_align(VerticalAlign::Center)
                .push(ColorPickerWidget::new(
                    primary_handle.clone(),
                    tr(Label::DeltaGradientPrimaryColor, lang),
                ))
                .push(ColorPickerWidget::new(
                    secondary_handle.clone(),
                    tr(Label::DeltaGradientSecondaryColor, lang),
                )),
        ));

    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::DeltaGradient {
            index,
            kind,
            primary: primary_handle,
            secondary: secondary_handle,
        }),
    )
}

pub(super) fn build_layout_background_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: SettingsLayoutBackground<ImageId>,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let kind = DropdownHandle::new(
        LayoutBackgroundSettingKind::labels(lang),
        Some(LayoutBackgroundSettingKind::from_background(value).index()),
    );
    let (primary, secondary) = layout_background_color_handles(value);
    let primary_handle = ColorPickerHandle::new(primary);
    let secondary_handle = ColorPickerHandle::new(secondary);
    let image_handle = ImageSelectButtonHandle::new(layout_background_image_id(value));
    let brightness_handle = setting_text_input_handle(
        layout_background_percentage(value, LayoutBackgroundPercentageField::Brightness),
        "",
        TextSettingKind::UInt,
    );
    let opacity_handle = setting_text_input_handle(
        layout_background_percentage(value, LayoutBackgroundPercentageField::Opacity),
        "",
        TextSettingKind::UInt,
    );
    let blur_handle = setting_text_input_handle(
        layout_background_percentage(value, LayoutBackgroundPercentageField::Blur),
        "",
        TextSettingKind::UInt,
    );

    let top_row = Column::new()
        .spacing(0.0)
        .push(dropdown_only_variant(lang, kind.clone(), &[0]))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[1],
            ColorPickerWidget::new(
                primary_handle.clone(),
                tr(Label::BackgroundPrimaryColor, lang),
            ),
        ))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[2, 3],
            Row::new()
                .spacing(10.0)
                .vertical_align(VerticalAlign::Center)
                .push(ColorPickerWidget::new(
                    primary_handle.clone(),
                    tr(Label::BackgroundPrimaryColor, lang),
                ))
                .push(ColorPickerWidget::new(
                    secondary_handle.clone(),
                    tr(Label::BackgroundSecondaryColor, lang),
                )),
        ))
        .push(dropdown_trailing_variant(
            lang,
            kind.clone(),
            &[4],
            ImageSelectButtonWidget::new(image_handle.clone()),
        ));

    let image_controls = Column::new()
        .spacing(6.0)
        .push(font_option_row(
            tr(Label::Brightness, lang),
            TextInputWidget::new(brightness_handle.clone()),
        ))
        .push(font_option_row(
            tr(Label::Opacity, lang),
            TextInputWidget::new(opacity_handle.clone()),
        ))
        .push(font_option_row(
            tr(Label::Blur, lang),
            TextInputWidget::new(blur_handle.clone()),
        ));

    let control = Column::new()
        .spacing(8.0)
        .push(top_row)
        .push(DropdownSelectionVisibility::new(
            image_controls,
            kind.clone(),
            &[4],
        ));

    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::LayoutBackground {
            index,
            kind,
            primary: primary_handle,
            secondary: secondary_handle,
            image: image_handle,
            brightness: brightness_handle,
            opacity: opacity_handle,
            blur: blur_handle,
        }),
    )
}

pub(super) fn build_color_row<Message: Clone + 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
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
                ToggleWidget::<Message>::new("", enabled.clone())
                    .with_style(toggle_style())
                    .with_message(apply_message),
            );
        control = control.push(ToggleVisibility::new(
            Flexible::new(ColorPickerWidget::new(handle.clone(), label)).grow(1.0),
            enabled.clone(),
        ));
        (
            setting_row_widgets(label, tooltip, setting_value_cell(control)),
            Some(SettingBinding::OptionalColor {
                index,
                enabled,
                handle,
            }),
        )
    } else {
        (
            setting_row_widgets(
                label,
                tooltip,
                setting_value_cell(ColorPickerWidget::new(handle.clone(), label)),
            ),
            Some(SettingBinding::Color { index, handle }),
        )
    }
}
