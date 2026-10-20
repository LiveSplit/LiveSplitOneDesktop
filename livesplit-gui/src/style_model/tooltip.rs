//! Tooltip appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use skia_safe::{Color, Point};
use std::time::Duration;

#[derive(Clone, PartialEq)]
pub struct TooltipStyle {
    pub delay: Duration,
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub max_width: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub offset_y: f32,
    pub border_radius: f32,
    pub border_width: f32,
    pub background: Color,
    pub border: Color,
    pub text: Color,
    pub shadow_color: Color,
    pub shadow_offset: Point,
}
