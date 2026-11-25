//! The color channels in the units displayed by the picker. The two axes of
//! the color plane share pointer geometry but have distinct numeric values.
//! Callers supply finite input; writes clamp to the channel's range and retain
//! HSV information that cannot be recovered from the resulting RGB color.

use crate::{graphics::color::editing::PickedColor, widgets::ColorPickerLabels};

const FULL_PERCENT: f32 = 100.0;
const FULL_TURN_DEGREES: f32 = 360.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Hue,
    Opacity,
    Saturation,
    Brightness,
}

impl Channel {
    pub(crate) fn max(self) -> f32 {
        if self == Self::Hue {
            FULL_TURN_DEGREES
        } else {
            FULL_PERCENT
        }
    }

    pub(crate) fn unit(self) -> &'static str {
        if self == Self::Hue { "°" } else { "%" }
    }

    pub(crate) fn label(self, labels: &ColorPickerLabels) -> &str {
        match self {
            Self::Hue => &labels.hue,
            Self::Opacity => &labels.opacity,
            Self::Saturation => &labels.saturation,
            Self::Brightness => &labels.brightness,
        }
    }

    pub(crate) fn read(self, draft: PickedColor) -> f32 {
        let (hue, saturation, brightness) = draft.hsv();
        match self {
            Self::Hue => hue,
            Self::Opacity => draft.color().a * FULL_PERCENT,
            Self::Saturation => saturation * FULL_PERCENT,
            Self::Brightness => brightness * FULL_PERCENT,
        }
    }

    /// One keyboard or accessibility step starts at the displayed integer.
    pub(crate) fn stepped(self, draft: PickedColor, amount: f32) -> f32 {
        self.read(draft).round() + amount
    }

    pub(crate) fn write(self, draft: PickedColor, value: f32) -> PickedColor {
        let (hue, saturation, brightness) = draft.hsv();
        let value = value.clamp(0.0, self.max());
        match self {
            Self::Hue => draft.with_hsv(value, saturation, brightness),
            Self::Opacity => draft.with_color(draft.color().with_alpha(value / FULL_PERCENT)),
            Self::Saturation => draft.with_hsv(hue, value / FULL_PERCENT, brightness),
            Self::Brightness => draft.with_hsv(hue, saturation, value / FULL_PERCENT),
        }
    }
}
