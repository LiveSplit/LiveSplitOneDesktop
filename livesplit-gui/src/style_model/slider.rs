//! Appearance of a percentage slider. Callers choose a palette and text style;
//! interaction and painting belong to the widget.

use crate::graphics::Color;

#[derive(Clone)]
pub struct SliderStyle {
    pub track: Color,
    pub filled: Color,
    pub thumb: Color,
    pub border: Color,
    pub focus: Color,
    pub text: Color,
    pub font_size: f32,
    pub font_families: &'static [&'static str],
}
