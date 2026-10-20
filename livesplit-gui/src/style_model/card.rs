//! Card appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use skia_safe::Point;

use crate::style_model::Insets;

#[derive(Clone)]
pub struct CardStyle {
    pub fill: skia_safe::Color,
    pub border: skia_safe::Color,
    pub shadow: skia_safe::Color,
    pub border_radius: f32,
    pub border_width: f32,
    pub padding: Insets,
    pub shadow_offset: Point,
}
