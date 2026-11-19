//! Dropdown appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::{Color, Point};

#[derive(Clone, Copy)]
pub struct DropdownColors {
    pub fill: Color,
    pub hover_fill: Color,
    pub pressed_fill: Color,
    pub border: Color,
    pub focused_border: Color,
    pub text: Color,
    pub placeholder: Color,
    pub disabled_text: Color,
    pub indicator: Color,
    pub popup_fill: Color,
    pub popup_border: Color,
    pub popup_hover_fill: Color,
    pub popup_hover_text: Color,
    pub popup_selected_fill: Color,
    pub popup_selected_text: Color,
}

#[derive(Clone)]
pub struct DropdownStyle {
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub padding_x: f32,
    pub padding_y: f32,
    pub border_radius: f32,
    pub border_width: f32,
    pub focused_border_width: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub indicator_size: f32,
    pub indicator_gap: f32,
    pub indicator_stroke_width: f32,
    pub popup_border_radius: f32,
    pub popup_border_width: f32,
    pub popup_item_height: f32,
    pub popup_item_padding_x: f32,
    pub popup_shadow: Color,
    pub popup_shadow_offset: Point,
    /// Whether whole wheel notches glide in the popup list (see
    /// `scroll::Glide`), already resolved through the user's motion
    /// preference and the platform's wheel policy.
    pub wheel_glide: bool,
    pub colors: DropdownColors,
}
