//! Visual feedback for the preset grid. Only ink moves; hit targets and
//! accessibility bounds stay fixed. The presenter supplies frame times and
//! can stop requesting frames as soon as all swatches have settled.

use crate::{
    graphics::color::editing::PresetColor, popup::content::color_picker::palette::Preset,
    widgets::ColorPickerStyle,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub(crate) struct Swatch {
    pub(crate) hover: f32,
    pub(crate) press: f32,
}

#[derive(Default)]
pub(crate) struct Feedback {
    // The wide palette has one extra swatch for transparency.
    swatches: [Swatch; PresetColor::ALL.len() + 1],
    hovered: Option<Preset>,
    pressed: Option<Preset>,
    last_frame: Option<Instant>,
}

impl Feedback {
    pub(crate) fn swatch(&self, preset: Preset) -> Swatch {
        self.swatches[preset.index()]
    }

    pub(crate) fn animating(&self) -> bool {
        self.last_frame.is_some()
    }

    pub(crate) fn target(
        &mut self,
        hovered: Option<Preset>,
        pressed: Option<Preset>,
        now: Instant,
        style: &ColorPickerStyle,
    ) {
        if (hovered, pressed) == (self.hovered, self.pressed) {
            return;
        }
        self.advance(now, style);
        self.hovered = hovered;
        self.pressed = pressed;
        self.last_frame = Some(now);
        self.advance(now, style);
    }

    /// A quick click can begin and end between paints. Start recovery from
    /// the depressed pose on activation, also giving keyboard and AT input
    /// a visible acknowledgement even when the color was already selected.
    pub(crate) fn activate(&mut self, preset: Preset, now: Instant, style: &ColorPickerStyle) {
        if !style.swatch_press_duration.is_zero() {
            self.advance(now, style);
            self.swatches[preset.index()].press = 1.0;
            self.last_frame = Some(now);
        }
    }

    pub(crate) fn advance(&mut self, now: Instant, style: &ColorPickerStyle) {
        let Some(last) = self.last_frame else { return };
        let elapsed = now.saturating_duration_since(last);
        let fraction = |duration: Duration| {
            if duration.is_zero() {
                1.0
            } else {
                (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.0)
            }
        };
        let hover_step = fraction(style.swatch_hover_duration);
        let press_step = fraction(style.swatch_press_duration);
        let mut moving = false;
        let hovered = self.hovered.map(Preset::index);
        let pressed = self.pressed.map(Preset::index);
        for (i, swatch) in self.swatches.iter_mut().enumerate() {
            for (value, active, step) in [
                (&mut swatch.hover, hovered == Some(i), hover_step),
                (&mut swatch.press, pressed == Some(i), press_step),
            ] {
                let goal: f32 = if active { 1.0 } else { 0.0 };
                *value = goal.clamp(*value - step, *value + step);
                moving |= *value != goal;
            }
        }
        self.last_frame = moving.then_some(now);
    }
}
