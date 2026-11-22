//! Selectable list appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::Color;

#[derive(Clone, Copy)]
pub struct SelectableListColors {
    pub border: Color,
    pub focused_border: Color,
    pub shadow: Color,
    pub odd_fill: Color,
    pub even_fill: Color,
    pub hover_fill: Color,
    /// Optional matched foreground for a hover highlight. None retains the
    /// row's ordinary or placeholder foreground.
    pub hover_text: Option<Color>,
    pub selected_fill_top: Color,
    pub selected_fill_bottom: Color,
    pub selected_hover_fill_top: Color,
    pub selected_hover_fill_bottom: Color,
    pub text: Color,
    pub selected_text: Color,
    pub placeholder_text: Color,
}

#[derive(Clone)]
pub struct SelectableListStyle {
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub row_height: f32,
    pub padding_x: f32,
    pub indent_width: f32,
    pub border_width: f32,
    pub focused_border_width: f32,
    pub border_radius: f32,
    pub colors: SelectableListColors,
}
