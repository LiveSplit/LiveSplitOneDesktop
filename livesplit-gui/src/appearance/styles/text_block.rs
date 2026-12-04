//! Text block appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::{Color, text::FontStyle};

#[derive(Clone, Copy, Default)]
pub enum TextBlockAlign {
    #[default]
    Start,
    Center,
}

#[derive(Clone)]
pub struct TextBlockStyle {
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub color: Color,
    pub italic_hint: bool,
    pub bold_hint: bool,
    pub wrap: bool,
    pub align: TextBlockAlign,
}

impl TextBlockStyle {
    /// The weight and slant the emphasis hints ask for.
    pub(crate) const fn font_style(&self) -> FontStyle {
        FontStyle::from_emphasis(self.bold_hint, self.italic_hint)
    }
}
