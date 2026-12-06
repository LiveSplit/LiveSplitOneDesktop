//! Retained fill choices for a setting. The row and popup share this UI-thread
//! draft; only its active variant is serialized. Timer-dependent colors are
//! resolved by core, and file selection belongs to the background binding.

use crate::{
    localization::Label,
    ui::settings_table::fills::color_conversion::{
        color_value_from_settings_color, settings_color_from_color_value,
    },
};
use livesplit_core::{
    component::timer::DeltaGradient as SettingsDeltaGradient,
    settings::{
        Color as SettingsColor, Gradient as SettingsGradient, ListGradient as SettingsListGradient,
        Value,
    },
};
use livesplit_gui::widgets::{ColorPickerHandle, ColorValue};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy)]
pub enum QuarterTurn {
    Clockwise,
    Counterclockwise,
}

impl QuarterTurn {
    /// Core stores horizontal fills left to right and vertical fills top to
    /// bottom. A leftward or upward result therefore reverses the stop order.
    pub fn apply(self, axis: Axis) -> (Axis, bool) {
        match axis {
            Axis::Horizontal => (Axis::Vertical, matches!(self, Self::Counterclockwise)),
            Axis::Vertical => (Axis::Horizontal, matches!(self, Self::Clockwise)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Transparent,
    Plain,
    Gradient(Axis),
    Alternating,
    Delta(Option<Axis>),
    Image,
}

impl Fill {
    pub fn from_gradient(gradient: SettingsGradient) -> (Self, SettingsColor, SettingsColor) {
        match gradient {
            SettingsGradient::Transparent => (
                Self::Transparent,
                SettingsColor::white(),
                SettingsColor::transparent(),
            ),
            // A newly introduced second stop fades the original color. Opening
            // an authored two-stop gradient always retains both original values.
            SettingsGradient::Plain(c) => (
                Self::Plain,
                c,
                SettingsColor {
                    alpha: if c.alpha == 0.0 { 1.0 } else { 0.0 },
                    ..c
                },
            ),
            SettingsGradient::Vertical(a, b) => (Self::Gradient(Axis::Vertical), a, b),
            SettingsGradient::Horizontal(a, b) => (Self::Gradient(Axis::Horizontal), a, b),
        }
    }

    pub fn label(self) -> Label {
        match self {
            Self::Transparent => Label::Transparent,
            Self::Plain => Label::Plain,
            Self::Gradient(Axis::Vertical) => Label::Vertical,
            Self::Gradient(Axis::Horizontal) => Label::Horizontal,
            Self::Alternating => Label::Alternating,
            Self::Delta(None) => Label::DeltaPlain,
            Self::Delta(Some(Axis::Vertical)) => Label::DeltaVertical,
            Self::Delta(Some(Axis::Horizontal)) => Label::DeltaHorizontal,
            Self::Image => Label::Image,
        }
    }

    pub fn delta(self) -> Option<SettingsDeltaGradient> {
        match self {
            Self::Delta(None) => Some(SettingsDeltaGradient::DeltaPlain),
            Self::Delta(Some(Axis::Vertical)) => Some(SettingsDeltaGradient::DeltaVertical),
            Self::Delta(Some(Axis::Horizontal)) => Some(SettingsDeltaGradient::DeltaHorizontal),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Gradient,
    List,
    Delta,
    Background,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Transparent,
    Plain,
    Gradient,
    Alternating,
    Delta,
    Image,
}

impl Mode {
    pub fn from_fill(fill: Fill) -> Self {
        match fill {
            Fill::Transparent => Self::Transparent,
            Fill::Plain => Self::Plain,
            Fill::Gradient(_) => Self::Gradient,
            Fill::Alternating => Self::Alternating,
            Fill::Delta(_) => Self::Delta,
            Fill::Image => Self::Image,
        }
    }

    pub fn initial(self) -> Fill {
        match self {
            Self::Transparent => Fill::Transparent,
            Self::Plain => Fill::Plain,
            Self::Gradient => Fill::Gradient(Axis::Vertical),
            Self::Alternating => Fill::Alternating,
            Self::Delta => Fill::Delta(None),
            Self::Image => Fill::Image,
        }
    }

    pub fn label(self) -> Label {
        match self {
            Self::Gradient => Label::GradientFill,
            Self::Delta => Label::Delta,
            other => other.initial().label(),
        }
    }
}

impl Family {
    pub fn modes(self) -> &'static [Mode] {
        match self {
            Family::Gradient => &[Mode::Transparent, Mode::Plain, Mode::Gradient],
            Family::List => &[
                Mode::Transparent,
                Mode::Plain,
                Mode::Gradient,
                Mode::Alternating,
            ],
            Family::Delta => &[Mode::Transparent, Mode::Plain, Mode::Gradient, Mode::Delta],
            Family::Background => &[Mode::Transparent, Mode::Plain, Mode::Gradient, Mode::Image],
        }
    }
}

/// Keep each direction when visiting a different page or reopening the popup.
/// The active mode determines which of those directions feeds the core setting.
#[derive(Clone, Copy)]
struct Selection {
    mode: Mode,
    gradient: Axis,
    delta: Option<Axis>,
}

impl Selection {
    fn fill(self) -> Fill {
        match self.mode {
            Mode::Gradient => Fill::Gradient(self.gradient),
            Mode::Delta => Fill::Delta(self.delta),
            mode => mode.initial(),
        }
    }

    fn select(&mut self, fill: Fill) {
        self.mode = Mode::from_fill(fill);
        match fill {
            Fill::Gradient(axis) => self.gradient = axis,
            Fill::Delta(axis) => self.delta = axis,
            _ => {}
        }
    }
}

/// A hidden second stop retains its full precision when changing fill modes.
/// The family restricts which modes the popup can select.
#[derive(Clone)]
pub struct GradientControls {
    pub family: Family,
    selection: Rc<Cell<Selection>>,
    pub primary: ColorPickerHandle,
    pub secondary: ColorPickerHandle,
}

impl GradientControls {
    pub fn from_gradient(family: Family, gradient: SettingsGradient) -> Self {
        let (kind, first, second) = Fill::from_gradient(gradient);
        Self::new(family, kind, first, second)
    }

    fn new(family: Family, kind: Fill, first: SettingsColor, second: SettingsColor) -> Self {
        let mut selection = Selection {
            mode: Mode::from_fill(kind),
            gradient: Axis::Vertical,
            delta: None,
        };
        selection.select(kind);
        Self {
            family,
            selection: Rc::new(Cell::new(selection)),
            primary: ColorPickerHandle::new(color_value_from_settings_color(first)),
            secondary: ColorPickerHandle::new(color_value_from_settings_color(second)),
        }
    }

    pub fn kind(&self) -> Fill {
        self.selection.get().fill()
    }

    /// The delta page keeps its choice even while a different fill is active.
    pub fn delta_axis(&self) -> Option<Axis> {
        self.selection.get().delta
    }

    pub fn select_mode(&self, mode: Mode) {
        if self.family.modes().contains(&mode) {
            self.selection.update(|s| Selection { mode, ..s });
        }
    }

    pub fn select(&self, fill: Fill) {
        if self.family.modes().contains(&Mode::from_fill(fill)) {
            self.selection.update(|mut s| {
                s.select(fill);
                s
            });
        }
    }

    pub fn key(&self) -> (Fill, ColorValue, ColorValue) {
        (self.kind(), self.primary.get(), self.secondary.get())
    }

    pub fn gradient(&self) -> Option<SettingsGradient> {
        let (kind, first, second) = self.key();
        let first = settings_color_from_color_value(first);
        let second = settings_color_from_color_value(second);
        Some(match kind {
            Fill::Transparent => SettingsGradient::Transparent,
            Fill::Plain => SettingsGradient::Plain(first),
            Fill::Gradient(Axis::Vertical) => SettingsGradient::Vertical(first, second),
            Fill::Gradient(Axis::Horizontal) => SettingsGradient::Horizontal(first, second),
            _ => return None,
        })
    }
}

pub struct GradientBinding {
    pub controls: GradientControls,
}

impl GradientBinding {
    pub fn gradient(value: SettingsGradient) -> Self {
        Self {
            controls: GradientControls::from_gradient(Family::Gradient, value),
        }
    }

    pub fn list(value: SettingsListGradient) -> Self {
        Self {
            controls: match value {
                SettingsListGradient::Same(g) => GradientControls::from_gradient(Family::List, g),
                SettingsListGradient::Alternating(a, b) => {
                    GradientControls::new(Family::List, Fill::Alternating, a, b)
                }
            },
        }
    }

    pub fn delta(value: SettingsDeltaGradient) -> Self {
        let kind = match value {
            SettingsDeltaGradient::Gradient(g) => {
                return Self {
                    controls: GradientControls::from_gradient(Family::Delta, g),
                };
            }
            SettingsDeltaGradient::DeltaPlain => Fill::Delta(None),
            SettingsDeltaGradient::DeltaVertical => Fill::Delta(Some(Axis::Vertical)),
            SettingsDeltaGradient::DeltaHorizontal => Fill::Delta(Some(Axis::Horizontal)),
        };
        Self {
            controls: GradientControls::new(
                Family::Delta,
                kind,
                SettingsColor::white(),
                SettingsColor::transparent(),
            ),
        }
    }

    pub fn current_value(&self, current: &Value) -> Option<Value> {
        let colors = &self.controls;
        let next = match (colors.family, current) {
            (Family::Gradient, Value::Gradient(_)) => Value::Gradient(colors.gradient()?),
            (Family::List, Value::ListGradient(_)) => {
                Value::ListGradient(if colors.kind() == Fill::Alternating {
                    SettingsListGradient::Alternating(
                        settings_color_from_color_value(colors.primary.get()),
                        settings_color_from_color_value(colors.secondary.get()),
                    )
                } else {
                    SettingsListGradient::Same(colors.gradient()?)
                })
            }
            (Family::Delta, Value::DeltaGradient(_)) => Value::DeltaGradient(
                colors
                    .kind()
                    .delta()
                    .or_else(|| colors.gradient().map(SettingsDeltaGradient::Gradient))?,
            ),
            _ => return None,
        };
        (&next != current).then_some(next)
    }
}
