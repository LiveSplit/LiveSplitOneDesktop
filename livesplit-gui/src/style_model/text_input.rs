//! Text input appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::Color;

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

/// The color of the caret a platform text editor draws over the field. The
/// retained renderer always draws its caret in the text color, so this only
/// matters where the platform edits the text (macOS).
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum TextInputCaret {
    /// The platform's own caret, as in every other field of the platform
    /// (on macOS the caret tinted with the system accent color).
    #[default]
    Platform,
    /// The text color. For fields drawn over a background the platform caret
    /// would vanish into, such as a table row selected with the accent color.
    Text,
}

/// How wide a field's digits are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum NumberSpacing {
    /// Each digit as wide as its shape, as in running text. The UI font's
    /// default: a 1 is much narrower than a 0.
    #[default]
    Proportional,
    /// Every digit equally wide (OpenType `tnum`), so numbers and times line
    /// up in columns and right-aligned values do not shift while they change.
    Tabular,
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
    pub number_spacing: NumberSpacing,
    pub invalid: bool,
    /// The caret color outside the error state; an invalid value always
    /// draws its caret in the error color with the text.
    pub caret: TextInputCaret,
    pub colors: TextInputColors,
}

impl TextInputStyle {
    pub(crate) fn line_height(&self) -> f32 {
        self.text_font_size * self.line_height_factor
    }

    /// The caret a platform editor draws now. A rejected value draws its
    /// caret in the error color with its text, whatever the caller chose, so
    /// the error reads the same in the caret as in the retained renderer.
    pub(crate) fn effective_caret(&self) -> TextInputCaret {
        if self.invalid {
            TextInputCaret::Text
        } else {
            self.caret
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        style_model::text_input::{TextInputCaret, TextInputStyle},
        theme::{Appearance, FONT_SIZE_TEXT_BOX},
    };

    #[test]
    fn an_invalid_value_draws_the_caret_in_the_text_color() {
        let mut style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
        let expect = |style: &TextInputStyle, caret| assert!(style.effective_caret() == caret);

        expect(&style, TextInputCaret::Platform);
        style.invalid = true;
        expect(&style, TextInputCaret::Text);
        style.invalid = false;
        style.caret = TextInputCaret::Text;
        expect(&style, TextInputCaret::Text);
    }
}
