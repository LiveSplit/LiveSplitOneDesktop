//! Panel appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::{
    graphics::{Color, Point},
    style_model::Insets,
};

#[derive(Clone)]
pub struct PanelStyle {
    pub background: Color,
    pub fill: Color,
    pub shadow: Color,
    pub viewport_padding: f32,
    pub content_padding: Insets,
    pub border_radius: f32,
    pub shadow_offset: Point,
    pub scrollbar_track: Color,
    pub scrollbar_thumb: Color,
    pub scrollbar_width: f32,
    pub scrollbar_margin: f32,
    pub scrollbar_radius: f32,
    pub scrollbar_min_thumb_height: f32,
    pub scrollbar_gutter: f32,
    /// Whether whole wheel notches glide to their target (see `scroll::Glide`),
    /// already resolved through the user's motion preference and the
    /// platform's wheel policy (`platform::input::wheel`). When false, wheel
    /// input scrolls at once.
    pub wheel_glide: bool,
}
