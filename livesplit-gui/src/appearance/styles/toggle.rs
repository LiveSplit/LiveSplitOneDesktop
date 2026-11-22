//! Toggle appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::Color;
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct ToggleColors {
    pub track_off: Color,
    pub track_on: Color,
    pub track_hover: Color,
    pub border: Color,
    pub focused_border: Color,
    pub thumb: Color,
    pub label: Color,
}

#[derive(Clone)]
pub struct ToggleStyle {
    pub animation_duration: Duration,
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub label_gap: f32,
    pub track_width: f32,
    pub track_height: f32,
    pub border_width: f32,
    pub focused_border_width: f32,
    pub thumb_inset: f32,
    pub colors: ToggleColors,
}
