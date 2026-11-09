//! Link appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::Color;

#[derive(Clone, Copy)]
pub struct LinkColors {
    pub text: Color,
    pub hover_text: Color,
    pub disabled_text: Color,
    pub focused_border: Color,
}

#[derive(Clone)]
pub struct LinkStyle {
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub border_radius: f32,
    pub focused_border_width: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub font_families: &'static [&'static str],
    pub colors: LinkColors,
}
