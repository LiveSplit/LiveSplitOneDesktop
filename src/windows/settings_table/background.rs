//! Existing color, gradient and layout-background conversions and variant mappings.
//!
//! Row construction lives elsewhere; callers supply the same selection indices
//! and control values. Image extraction may populate the supplied cache as before;
//! this module does not load files or own dialog workflows. Percentage parsing and
//! color ordering deliberately preserve the serialized settings contract.

use super::{
    ColorValue, ImageCache, ImageId, ImageSelectButtonHandle, Label, Lang, SettingsBackgroundImage,
    SettingsColor, SettingsDeltaGradient, SettingsGradient, SettingsLayoutBackground,
    SettingsListGradient, tr,
};

pub(super) fn settings_color_from_color_value(color: ColorValue) -> SettingsColor {
    SettingsColor::rgba(color.r, color.g, color.b, color.a)
}

pub(super) fn color_value_from_settings_color(color: SettingsColor) -> ColorValue {
    ColorValue::new(color.red, color.green, color.blue, color.alpha)
}

pub(super) fn gradient_color_handles(value: SettingsGradient) -> (ColorValue, ColorValue) {
    match value {
        SettingsGradient::Transparent => (
            color_value_from_settings_color(SettingsColor::white()),
            color_value_from_settings_color(SettingsColor::white()),
        ),
        SettingsGradient::Plain(color) => {
            let color = color_value_from_settings_color(color);
            (color, color)
        }
        SettingsGradient::Vertical(top, bottom) | SettingsGradient::Horizontal(top, bottom) => (
            color_value_from_settings_color(top),
            color_value_from_settings_color(bottom),
        ),
    }
}

pub(super) fn gradient_value_from_controls(
    selected_kind: usize,
    primary: ColorValue,
    secondary: ColorValue,
) -> Option<SettingsGradient> {
    let primary = settings_color_from_color_value(primary);
    let secondary = settings_color_from_color_value(secondary);
    match GradientSettingKind::from_index(selected_kind)? {
        GradientSettingKind::Transparent => Some(SettingsGradient::Transparent),
        GradientSettingKind::Plain => Some(SettingsGradient::Plain(primary)),
        GradientSettingKind::Vertical => Some(SettingsGradient::Vertical(primary, secondary)),
        GradientSettingKind::Horizontal => Some(SettingsGradient::Horizontal(primary, secondary)),
    }
}

pub(super) fn list_gradient_color_handles(value: SettingsListGradient) -> (ColorValue, ColorValue) {
    match value {
        SettingsListGradient::Same(gradient) => gradient_color_handles(gradient),
        SettingsListGradient::Alternating(even, odd) => (
            color_value_from_settings_color(even),
            color_value_from_settings_color(odd),
        ),
    }
}

pub(super) fn list_gradient_value_from_controls(
    selected_kind: usize,
    primary: ColorValue,
    secondary: ColorValue,
) -> Option<SettingsListGradient> {
    let primary = settings_color_from_color_value(primary);
    let secondary = settings_color_from_color_value(secondary);
    match ListGradientSettingKind::from_index(selected_kind)? {
        ListGradientSettingKind::Transparent => {
            Some(SettingsListGradient::Same(SettingsGradient::Transparent))
        }
        ListGradientSettingKind::Plain => {
            Some(SettingsListGradient::Same(SettingsGradient::Plain(primary)))
        }
        ListGradientSettingKind::Vertical => Some(SettingsListGradient::Same(
            SettingsGradient::Vertical(primary, secondary),
        )),
        ListGradientSettingKind::Horizontal => Some(SettingsListGradient::Same(
            SettingsGradient::Horizontal(primary, secondary),
        )),
        ListGradientSettingKind::Alternating => {
            Some(SettingsListGradient::Alternating(primary, secondary))
        }
    }
}

pub(super) fn delta_gradient_color_handles(
    value: SettingsDeltaGradient,
) -> (ColorValue, ColorValue) {
    match value {
        SettingsDeltaGradient::Gradient(gradient) => gradient_color_handles(gradient),
        SettingsDeltaGradient::DeltaPlain
        | SettingsDeltaGradient::DeltaVertical
        | SettingsDeltaGradient::DeltaHorizontal => (
            color_value_from_settings_color(SettingsColor::white()),
            color_value_from_settings_color(SettingsColor::white()),
        ),
    }
}

pub(super) fn delta_gradient_value_from_controls(
    selected_kind: usize,
    primary: ColorValue,
    secondary: ColorValue,
) -> Option<SettingsDeltaGradient> {
    let primary = settings_color_from_color_value(primary);
    let secondary = settings_color_from_color_value(secondary);
    match DeltaGradientSettingKind::from_index(selected_kind)? {
        DeltaGradientSettingKind::Transparent => Some(SettingsDeltaGradient::Gradient(
            SettingsGradient::Transparent,
        )),
        DeltaGradientSettingKind::Plain => Some(SettingsDeltaGradient::Gradient(
            SettingsGradient::Plain(primary),
        )),
        DeltaGradientSettingKind::Vertical => Some(SettingsDeltaGradient::Gradient(
            SettingsGradient::Vertical(primary, secondary),
        )),
        DeltaGradientSettingKind::Horizontal => Some(SettingsDeltaGradient::Gradient(
            SettingsGradient::Horizontal(primary, secondary),
        )),
        DeltaGradientSettingKind::DeltaPlain => Some(SettingsDeltaGradient::DeltaPlain),
        DeltaGradientSettingKind::DeltaVertical => Some(SettingsDeltaGradient::DeltaVertical),
        DeltaGradientSettingKind::DeltaHorizontal => Some(SettingsDeltaGradient::DeltaHorizontal),
    }
}

pub(super) fn layout_background_color_handles(
    value: SettingsLayoutBackground<ImageId>,
) -> (ColorValue, ColorValue) {
    match value {
        SettingsLayoutBackground::Gradient(gradient) => gradient_color_handles(gradient),
        SettingsLayoutBackground::Image(_) => (
            color_value_from_settings_color(SettingsColor::white()),
            color_value_from_settings_color(SettingsColor::white()),
        ),
    }
}

pub(super) fn layout_background_image_id(value: SettingsLayoutBackground<ImageId>) -> ImageId {
    match value {
        SettingsLayoutBackground::Gradient(_) => ImageId::default(),
        SettingsLayoutBackground::Image(image) => image.image,
    }
}

#[derive(Clone, Copy)]
pub(super) enum LayoutBackgroundPercentageField {
    Brightness,
    Opacity,
    Blur,
}

pub(super) fn layout_background_percentage(
    value: SettingsLayoutBackground<ImageId>,
    field: LayoutBackgroundPercentageField,
) -> String {
    let value = match value {
        SettingsLayoutBackground::Image(image) => match field {
            LayoutBackgroundPercentageField::Brightness => image.brightness,
            LayoutBackgroundPercentageField::Opacity => image.opacity,
            LayoutBackgroundPercentageField::Blur => image.blur,
        },
        SettingsLayoutBackground::Gradient(_) => match field {
            LayoutBackgroundPercentageField::Brightness
            | LayoutBackgroundPercentageField::Opacity => 1.0,
            LayoutBackgroundPercentageField::Blur => 0.0,
        },
    };
    ((value * 100.0).round() as u64).to_string()
}

pub(super) fn parse_percentage_text(text: &str) -> Option<f32> {
    let value = text.trim().parse::<u64>().ok()?;
    (value <= 100).then_some(value as f32 / 100.0)
}

pub(super) struct LayoutBackgroundControlValues<'a> {
    pub(super) selected_kind: usize,
    pub(super) primary: ColorValue,
    pub(super) secondary: ColorValue,
    pub(super) image: &'a ImageSelectButtonHandle,
    pub(super) brightness: &'a str,
    pub(super) opacity: &'a str,
    pub(super) blur: &'a str,
    pub(super) image_cache: Option<&'a mut ImageCache>,
}

pub(super) fn layout_background_value_from_controls(
    controls: LayoutBackgroundControlValues<'_>,
) -> Option<SettingsLayoutBackground<ImageId>> {
    let LayoutBackgroundControlValues {
        selected_kind,
        primary,
        secondary,
        image,
        brightness,
        opacity,
        blur,
        image_cache,
    } = controls;
    let primary = settings_color_from_color_value(primary);
    let secondary = settings_color_from_color_value(secondary);

    match LayoutBackgroundSettingKind::from_index(selected_kind)? {
        LayoutBackgroundSettingKind::Transparent => Some(SettingsLayoutBackground::Gradient(
            SettingsGradient::Transparent,
        )),
        LayoutBackgroundSettingKind::Plain => Some(SettingsLayoutBackground::Gradient(
            SettingsGradient::Plain(primary),
        )),
        LayoutBackgroundSettingKind::Vertical => Some(SettingsLayoutBackground::Gradient(
            SettingsGradient::Vertical(primary, secondary),
        )),
        LayoutBackgroundSettingKind::Horizontal => Some(SettingsLayoutBackground::Gradient(
            SettingsGradient::Horizontal(primary, secondary),
        )),
        LayoutBackgroundSettingKind::Image => {
            if let (Some(image_cache), Some(selected_image)) = (image_cache, image.selected_image())
            {
                let _ = image_cache.cache(selected_image.id(), || selected_image.clone());
            }

            Some(SettingsLayoutBackground::Image(SettingsBackgroundImage {
                image: image.image_id(),
                brightness: parse_percentage_text(brightness)?,
                opacity: parse_percentage_text(opacity)?,
                blur: parse_percentage_text(blur)?,
            }))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GradientSettingKind {
    Transparent,
    Plain,
    Vertical,
    Horizontal,
}

impl GradientSettingKind {
    pub(super) fn labels(lang: Option<Lang>) -> Vec<&'static str> {
        vec![
            tr(Label::Transparent, lang),
            tr(Label::Plain, lang),
            tr(Label::Vertical, lang),
            tr(Label::Horizontal, lang),
        ]
    }

    pub(super) const fn index(self) -> usize {
        match self {
            Self::Transparent => 0,
            Self::Plain => 1,
            Self::Vertical => 2,
            Self::Horizontal => 3,
        }
    }

    const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Transparent),
            1 => Some(Self::Plain),
            2 => Some(Self::Vertical),
            3 => Some(Self::Horizontal),
            _ => None,
        }
    }

    pub(super) const fn from_gradient(gradient: SettingsGradient) -> Self {
        match gradient {
            SettingsGradient::Transparent => Self::Transparent,
            SettingsGradient::Plain(_) => Self::Plain,
            SettingsGradient::Vertical(_, _) => Self::Vertical,
            SettingsGradient::Horizontal(_, _) => Self::Horizontal,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ListGradientSettingKind {
    Transparent,
    Plain,
    Vertical,
    Horizontal,
    Alternating,
}

impl ListGradientSettingKind {
    pub(super) fn labels(lang: Option<Lang>) -> Vec<&'static str> {
        vec![
            tr(Label::Transparent, lang),
            tr(Label::Plain, lang),
            tr(Label::Vertical, lang),
            tr(Label::Horizontal, lang),
            tr(Label::Alternating, lang),
        ]
    }

    pub(super) const fn index(self) -> usize {
        match self {
            Self::Transparent => 0,
            Self::Plain => 1,
            Self::Vertical => 2,
            Self::Horizontal => 3,
            Self::Alternating => 4,
        }
    }

    const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Transparent),
            1 => Some(Self::Plain),
            2 => Some(Self::Vertical),
            3 => Some(Self::Horizontal),
            4 => Some(Self::Alternating),
            _ => None,
        }
    }

    pub(super) const fn from_gradient(gradient: SettingsListGradient) -> Self {
        match gradient {
            SettingsListGradient::Same(gradient) => match gradient {
                SettingsGradient::Transparent => Self::Transparent,
                SettingsGradient::Plain(_) => Self::Plain,
                SettingsGradient::Vertical(_, _) => Self::Vertical,
                SettingsGradient::Horizontal(_, _) => Self::Horizontal,
            },
            SettingsListGradient::Alternating(_, _) => Self::Alternating,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DeltaGradientSettingKind {
    Transparent,
    Plain,
    Vertical,
    Horizontal,
    DeltaPlain,
    DeltaVertical,
    DeltaHorizontal,
}

impl DeltaGradientSettingKind {
    pub(super) fn labels(lang: Option<Lang>) -> Vec<&'static str> {
        vec![
            tr(Label::Transparent, lang),
            tr(Label::Plain, lang),
            tr(Label::Vertical, lang),
            tr(Label::Horizontal, lang),
            tr(Label::DeltaPlain, lang),
            tr(Label::DeltaVertical, lang),
            tr(Label::DeltaHorizontal, lang),
        ]
    }

    pub(super) const fn index(self) -> usize {
        match self {
            Self::Transparent => 0,
            Self::Plain => 1,
            Self::Vertical => 2,
            Self::Horizontal => 3,
            Self::DeltaPlain => 4,
            Self::DeltaVertical => 5,
            Self::DeltaHorizontal => 6,
        }
    }

    const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Transparent),
            1 => Some(Self::Plain),
            2 => Some(Self::Vertical),
            3 => Some(Self::Horizontal),
            4 => Some(Self::DeltaPlain),
            5 => Some(Self::DeltaVertical),
            6 => Some(Self::DeltaHorizontal),
            _ => None,
        }
    }

    pub(super) const fn from_gradient(gradient: SettingsDeltaGradient) -> Self {
        match gradient {
            SettingsDeltaGradient::Gradient(gradient) => match gradient {
                SettingsGradient::Transparent => Self::Transparent,
                SettingsGradient::Plain(_) => Self::Plain,
                SettingsGradient::Vertical(_, _) => Self::Vertical,
                SettingsGradient::Horizontal(_, _) => Self::Horizontal,
            },
            SettingsDeltaGradient::DeltaPlain => Self::DeltaPlain,
            SettingsDeltaGradient::DeltaVertical => Self::DeltaVertical,
            SettingsDeltaGradient::DeltaHorizontal => Self::DeltaHorizontal,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LayoutBackgroundSettingKind {
    Transparent,
    Plain,
    Vertical,
    Horizontal,
    Image,
}

impl LayoutBackgroundSettingKind {
    pub(super) fn labels(lang: Option<Lang>) -> Vec<&'static str> {
        vec![
            tr(Label::Transparent, lang),
            tr(Label::Plain, lang),
            tr(Label::Vertical, lang),
            tr(Label::Horizontal, lang),
            tr(Label::Image, lang),
        ]
    }

    pub(super) const fn index(self) -> usize {
        match self {
            Self::Transparent => 0,
            Self::Plain => 1,
            Self::Vertical => 2,
            Self::Horizontal => 3,
            Self::Image => 4,
        }
    }

    pub(super) const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Transparent),
            1 => Some(Self::Plain),
            2 => Some(Self::Vertical),
            3 => Some(Self::Horizontal),
            4 => Some(Self::Image),
            _ => None,
        }
    }

    pub(super) const fn from_background(background: SettingsLayoutBackground<ImageId>) -> Self {
        match background {
            SettingsLayoutBackground::Gradient(gradient) => match gradient {
                SettingsGradient::Transparent => Self::Transparent,
                SettingsGradient::Plain(_) => Self::Plain,
                SettingsGradient::Vertical(_, _) => Self::Vertical,
                SettingsGradient::Horizontal(_, _) => Self::Horizontal,
            },
            SettingsLayoutBackground::Image(_) => Self::Image,
        }
    }
}
