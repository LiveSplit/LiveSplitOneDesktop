//! Width-dependent arrangement of the standard presets. The wide grid has a
//! spare cell for clearing opacity. This action retains the stop's RGB so a
//! fade can be reversed simply by raising opacity again.

use crate::{
    graphics::color::editing::{ColorValue, PREDEFINED_COLORS},
    widgets::ColorPickerStyle,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Palette {
    Compact,
    Wide,
}

#[derive(Clone, Copy)]
pub(crate) enum Preset {
    Color(ColorValue),
    Transparent,
}

impl Preset {
    pub(crate) fn apply(self, previous: ColorValue) -> ColorValue {
        match self {
            Self::Color(color) => color,
            Self::Transparent => previous.with_alpha(0.0),
        }
    }
}

impl Palette {
    pub(crate) fn fitting(style: &ColorPickerStyle, width: f32) -> Self {
        if Self::Wide.width(style) + 2.0 * style.popup_padding <= width {
            Self::Wide
        } else {
            Self::Compact
        }
    }

    pub(crate) fn columns(self) -> usize {
        match self {
            Self::Compact => 7,
            Self::Wide => 11,
        }
    }

    pub(crate) fn width(self, style: &ColorPickerStyle) -> f32 {
        let columns = self.columns();
        style.swatch_size * columns as f32 + style.swatch_gap * (columns - 1) as f32
    }

    pub(crate) fn count(self) -> usize {
        PREDEFINED_COLORS.len() + usize::from(self == Self::Wide)
    }

    pub(crate) fn get(self, index: usize) -> Option<Preset> {
        if self == Self::Wide && index == PREDEFINED_COLORS.len() {
            Some(Preset::Transparent)
        } else {
            PREDEFINED_COLORS.get(index).copied().map(Preset::Color)
        }
    }

    pub(crate) fn iter(self) -> impl Iterator<Item = Preset> {
        PREDEFINED_COLORS
            .iter()
            .copied()
            .map(Preset::Color)
            .chain((self == Self::Wide).then_some(Preset::Transparent))
    }
}
