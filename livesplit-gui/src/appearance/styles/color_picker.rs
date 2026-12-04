//! Color picker appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::{
    appearance::styles::TooltipStyle,
    graphics::{Color, Point},
};

use std::time::Duration;

#[derive(Clone, Copy)]
pub struct ColorPickerColors {
    pub button_outline: Color,
    pub button_border: Color,
    pub button_hover_border: Color,
    pub button_pressed_border: Color,
    pub button_focus_border: Color,
    pub popup_fill: Color,
    pub popup_border: Color,
    pub text: Color,
    pub muted_text: Color,
    pub input_fill: Color,
    pub input_border: Color,
    pub input_focus_border: Color,
    pub input_text: Color,
    pub invalid_input_text: Color,
    pub checker_light: Color,
    pub checker_dark: Color,
    pub slider_knob: Color,
    pub slider_knob_border: Color,
    pub cursor_outline: Color,
}

#[derive(Clone)]
pub struct ColorPickerStyle {
    pub button_width: f32,
    pub button_height: f32,
    pub button_border_radius: f32,
    pub button_border_width: f32,
    /// Keyboard outline shared by the picker controls in either popup host.
    pub focused_border_width: f32,
    pub popup_width: f32,
    pub popup_padding: f32,
    pub popup_border_radius: f32,
    pub popup_border_width: f32,
    pub popup_shadow: Color,
    pub popup_shadow_offset: Point,
    pub gradient_width: f32,
    pub gradient_height: f32,
    pub preview_size: f32,
    pub preview_tooltip: TooltipStyle,
    pub slider_height: f32,
    pub input_height: f32,
    /// Caption type size and single-line height in logical pixels.
    pub caption_font_size: f32,
    pub caption_height: f32,
    pub input_gap: f32,
    pub section_gap: f32,
    pub checker_size: f32,
    pub swatch_size: f32,
    pub swatch_gap: f32,
    /// Time for the hover ring and pressed face to reach their new states.
    /// Zero keeps the feedback instantaneous under reduced motion.
    pub swatch_hover_duration: Duration,
    pub swatch_press_duration: Duration,
    pub colors: ColorPickerColors,
}

impl ColorPickerStyle {
    /// Keep the color and its checkerboard concentric with the button border.
    pub fn button_inner_radius(&self) -> f32 {
        (self.button_border_radius - self.button_border_width).max(0.0)
    }
}
