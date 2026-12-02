//! Panel appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::{
    appearance::styles::Insets,
    graphics::{Color, Point},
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
    pub scrollbar_thumb_hover: Color,
    pub scrollbar_width: f32,
    pub scrollbar_margin: f32,
    pub scrollbar_radius: f32,
    pub scrollbar_min_thumb_height: f32,
    /// Whether whole wheel notches glide to their target (see `scroll::Glide`),
    /// already resolved through the user's motion preference and the
    /// platform's wheel policy (`interaction::scroll::wheel`). When false, wheel
    /// input scrolls at once.
    pub wheel_glide: bool,
    /// Animate keyboard scrolling when full motion is requested. Keyboard
    /// input is discrete even on platforms that deliver native wheel momentum.
    pub keyboard_glide: bool,
}

impl PanelStyle {
    /// Thickness of a scrollbar lane with the configured margin on both sides,
    /// in logical pixels. Hosts can reserve this space before content overflows.
    pub fn scrollbar_lane_width(&self) -> f32 {
        self.scrollbar_width + 2.0 * self.scrollbar_margin
    }
}
