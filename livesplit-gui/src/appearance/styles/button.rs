//! Button appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::Color;

#[derive(Clone, Copy)]
pub struct ButtonColors {
    pub fill_top: Color,
    pub fill_bottom: Color,
    pub hover_fill_top: Color,
    pub hover_fill_bottom: Color,
    pub pressed_fill_top: Color,
    pub pressed_fill_bottom: Color,
    pub disabled_fill_top: Color,
    pub disabled_fill_bottom: Color,
    pub border: Color,
    pub focused_border: Color,
    pub text: Color,
    pub hover_text: Color,
    pub pressed_text: Color,
    pub disabled_text: Color,
}

#[derive(Clone)]
pub struct ButtonStyle {
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub border_radius: f32,
    pub border_width: f32,
    pub focused_border_width: f32,
    /// Logical space outside the control reserved by its host for the keyboard
    /// outline. This affects painting and focus reveal, never measurement or
    /// icon size. Zero keeps the border inside the ordinary control bounds.
    /// The border radius applies to these expanded focus bounds.
    pub focus_outset: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub font_families: &'static [&'static str],
    pub colors: ButtonColors,
}
