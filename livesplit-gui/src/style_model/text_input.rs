//! Text input appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use skia_safe::Color;

#[derive(Clone, Copy)]
pub struct TextInputColors {
    pub fill: Color,
    pub border: Color,
    pub focused_border: Color,
    pub invalid_border: Color,
    pub label: Color,
    pub text: Color,
    pub invalid_text: Color,
    pub placeholder: Color,
    pub selection: Color,
    pub unfocused_selection: Color,
    /// Override selected glyphs for a matched contrast pair. None preserves the
    /// normal/invalid foreground, including existing caller-defined styles.
    pub selected_text: Option<Color>,
    pub preedit_text: Color,
    pub preedit_background: Color,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum TextInputSingleLineAlign {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Clone)]
pub struct TextInputStyle {
    pub label_font_size: f32,
    pub text_font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub border_radius: f32,
    pub border_width: f32,
    pub focused_border_width: f32,
    pub line_height_factor: f32,
    pub caret_width: f32,
    pub single_line_layout_width: f32,
    pub single_line_scroll_padding: f32,
    pub single_line_text_align: TextInputSingleLineAlign,
    pub reserve_trailing_text_space: bool,
    pub trailing_text_gap: f32,
    pub font_families: &'static [&'static str],
    pub invalid: bool,
    pub colors: TextInputColors,
}

impl TextInputStyle {
    pub(crate) fn line_height(&self) -> f32 {
        self.text_font_size * self.line_height_factor
    }
}
