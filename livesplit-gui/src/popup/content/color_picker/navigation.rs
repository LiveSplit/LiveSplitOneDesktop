//! Shared picker controls and their logical bounds. A keyboard stop, pointer
//! hit and accessible slider use the same channel and its displayed units.
//! The picker owns the draft; navigation only proposes a changed value.

use crate::{
    graphics::{Point, Rect, color::editing::PickedColor},
    popup::content::color_picker::{ColorPickerPopup, geometry::ColorPickerDragTarget},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    Hue,
    Opacity,
    Saturation,
    Brightness,
}

impl Channel {
    pub(crate) fn max(self) -> f32 {
        if self == Self::Hue { 360.0 } else { 100.0 }
    }

    pub(crate) fn read(self, draft: PickedColor) -> f32 {
        let (hue, saturation, brightness) = draft.hsv();
        match self {
            Self::Hue => hue,
            Self::Opacity => draft.color().a * 100.0,
            Self::Saturation => saturation * 100.0,
            Self::Brightness => brightness * 100.0,
        }
    }

    pub(crate) fn write(self, draft: PickedColor, value: f32) -> PickedColor {
        let (hue, saturation, brightness) = draft.hsv();
        let value = value.clamp(0.0, self.max());
        match self {
            Self::Hue => draft.with_hsv(value, saturation, brightness),
            Self::Opacity => draft.with_color(draft.color().with_alpha(value / 100.0)),
            Self::Saturation => draft.with_hsv(hue, value / 100.0, brightness),
            Self::Brightness => draft.with_hsv(hue, saturation, value / 100.0),
        }
    }
}

/// The sampler and copy swatch are adjacent buttons with different effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorAction {
    Sample,
    Copy,
}

/// The two axes of the color plane share a tab stop, as do the preset swatches.
/// Arrow keys choose the axis or swatch within each group.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Channel(Channel),
    Field(usize),
    Format,
    Action(ColorAction),
    Swatch(usize),
}

impl Target {
    pub(crate) fn ordinal(self, fields: usize) -> usize {
        match self {
            Self::Channel(Channel::Saturation | Channel::Brightness) => 0,
            Self::Action(ColorAction::Sample) => 1,
            Self::Action(ColorAction::Copy) => 2,
            Self::Channel(Channel::Hue) => 3,
            Self::Channel(Channel::Opacity) => 4,
            Self::Field(index) => 5 + index,
            Self::Format => 5 + fields,
            Self::Swatch(_) => 6 + fields,
        }
    }

    pub(crate) fn from_ordinal(index: usize, fields: usize) -> Option<Self> {
        Some(match index {
            0 => Self::Channel(Channel::Saturation),
            1 => Self::Action(ColorAction::Sample),
            2 => Self::Action(ColorAction::Copy),
            3 => Self::Channel(Channel::Hue),
            4 => Self::Channel(Channel::Opacity),
            i if i < 5 + fields => Self::Field(i - 5),
            i if i == 5 + fields => Self::Format,
            i if i == 6 + fields => Self::Swatch(0),
            _ => return None,
        })
    }

    pub(crate) fn rect(self, picker: &ColorPickerPopup) -> Rect {
        let geometry = picker.geometry();
        let width = picker.request.logical_width as f32;
        let height = picker.popup_height() as f32;
        match self {
            Self::Channel(Channel::Saturation | Channel::Brightness) => {
                geometry.gradient_rect(width, height)
            }
            Self::Channel(Channel::Hue) => geometry.hue_rect(width, height),
            Self::Channel(Channel::Opacity) => geometry.alpha_rect(width, height),
            Self::Field(i) => geometry.input_rect(i, width, height),
            Self::Action(ColorAction::Sample) => geometry.eyedropper_rect(height),
            Self::Action(ColorAction::Copy) => geometry.preview_rect(height),
            Self::Format => geometry.mode_button_rect(width, height),
            Self::Swatch(i) => geometry.swatch_rect(i, width, height),
        }
    }

    pub(crate) fn at(picker: &ColorPickerPopup, point: Point) -> Option<Self> {
        let geometry = picker.geometry();
        let width = picker.request.logical_width as f32;
        let height = picker.popup_height() as f32;
        if let Some(target) = geometry.hit_drag_target(width, height, point) {
            return Some(match target {
                ColorPickerDragTarget::SaturationValue => Self::Channel(Channel::Saturation),
                ColorPickerDragTarget::Hue => Self::Channel(Channel::Hue),
                ColorPickerDragTarget::Alpha => Self::Channel(Channel::Opacity),
            });
        }
        if geometry.eyedropper_rect(height).contains(point) {
            return Some(Self::Action(ColorAction::Sample));
        }
        if geometry.hits_preview(height, point) {
            return Some(Self::Action(ColorAction::Copy));
        }
        if geometry.mode_button_rect(width, height).contains(point) {
            return Some(Self::Format);
        }
        geometry
            .hit_input(width, height, point)
            .map(Self::Field)
            .or_else(|| geometry.hit_swatch(width, height, point).map(Self::Swatch))
    }
}
