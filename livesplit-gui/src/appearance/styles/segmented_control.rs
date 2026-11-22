//! Segmented control appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::Color;

#[derive(Clone, Copy)]
pub struct SegmentedControlColors {
    pub fill_top: Color,
    pub fill_bottom: Color,
    pub hover_fill_top: Color,
    pub hover_fill_bottom: Color,
    pub selected_fill_top: Color,
    pub selected_fill_bottom: Color,
    pub border: Color,
    pub focused_border: Color,
    pub text: Color,
    pub selected_text: Color,
}

#[derive(Clone)]
pub struct SegmentedControlStyle {
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub padding_x: f32,
    pub border_radius: f32,
    pub bottom_border_radius: f32,
    pub draw_bottom_border: bool,
    pub border_width: f32,
    pub focused_border_width: f32,
    pub min_height: f32,
    pub colors: SegmentedControlColors,
}
