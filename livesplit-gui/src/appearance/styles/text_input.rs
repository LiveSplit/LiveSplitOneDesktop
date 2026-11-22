//! Text input appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::{Color, text::TextStyle};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

/// Where a single line of text sits in its field; derived from
/// [`TextInputContent`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextInputSingleLineAlign {
    #[default]
    Start,
    Center,
    End,
}

/// The color of the caret a platform text editor draws over the field. The
/// retained renderer always draws its caret in the text color, so this only
/// matters where the platform edits the text (macOS).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextInputCaret {
    /// The platform's own caret, as in every other field of the platform
    /// (on macOS the caret tinted with the system accent color).
    #[default]
    Platform,
    /// The text color. For fields drawn over a background the platform caret
    /// would vanish into, such as a table row selected with the accent color.
    Text,
}

/// What a field holds, which decides both where its single line of text sits
/// and how wide its digits are.
///
/// The two are one choice on purpose. Numbers and times line up at their
/// trailing edge with equally wide digits, so values in a column align and a
/// value keeps its place while it is typed; text starts at the leading edge
/// with the font's own digit widths. Setting them separately once let a time
/// field end up left-aligned (and another with proportional digits), so a
/// field states what it holds and the style derives both from it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum TextInputContent {
    /// Names, paths and other running text: at the leading edge, with
    /// proportional digits.
    #[default]
    Text,
    /// A number or a time: at the trailing edge, with tabular digits.
    Number,
    /// A number in a compact box sized for its value, such as the color
    /// picker's channel fields: centered under the box's label, with tabular
    /// digits. Never at the leading edge.
    CompactNumber,
}

impl TextInputContent {
    /// Where a single line of this content sits in the field.
    pub fn alignment(self) -> TextInputSingleLineAlign {
        match self {
            Self::Text => TextInputSingleLineAlign::Start,
            Self::Number => TextInputSingleLineAlign::End,
            Self::CompactNumber => TextInputSingleLineAlign::Center,
        }
    }

    /// How wide this content's digits are.
    pub fn number_spacing(self) -> NumberSpacing {
        match self {
            Self::Text => NumberSpacing::Proportional,
            Self::Number | Self::CompactNumber => NumberSpacing::Tabular,
        }
    }
}

/// How wide a field's digits are; derived from [`TextInputContent`].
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

impl NumberSpacing {
    /// Apply to a fresh run, preserving the font defaults for ordinary text.
    pub(crate) fn apply(self, style: &mut TextStyle) {
        if self == Self::Tabular {
            // OpenType's tabular-figure feature gives every digit the same advance.
            const TABULAR_NUMBERS_FEATURE: &str = "tnum";
            const FONT_FEATURE_ON: i32 = 1;
            style.add_font_feature(TABULAR_NUMBERS_FEATURE, FONT_FEATURE_ON);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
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
    /// What the field holds, which decides its alignment and digit widths.
    pub content: TextInputContent,
    pub reserve_trailing_text_space: bool,
    pub trailing_text_gap: f32,
    pub font_families: &'static [&'static str],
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
    use crate::appearance::{
        styles::text_input::{
            NumberSpacing, TextInputCaret, TextInputContent, TextInputSingleLineAlign,
            TextInputStyle,
        },
        theme::{Appearance, FONT_SIZE_TEXT_BOX},
    };

    #[test]
    fn numbers_are_never_at_the_leading_edge_and_always_have_tabular_digits() {
        for content in [TextInputContent::Number, TextInputContent::CompactNumber] {
            assert_ne!(content.alignment(), TextInputSingleLineAlign::Start);
            assert_eq!(content.number_spacing(), NumberSpacing::Tabular);
        }

        assert_eq!(
            TextInputContent::Number.alignment(),
            TextInputSingleLineAlign::End
        );
        assert_eq!(
            TextInputContent::CompactNumber.alignment(),
            TextInputSingleLineAlign::Center
        );
        assert_eq!(
            TextInputContent::Text.alignment(),
            TextInputSingleLineAlign::Start
        );
        assert_eq!(
            TextInputContent::Text.number_spacing(),
            NumberSpacing::Proportional
        );

        // Fields hold text unless their caller says otherwise.
        assert_eq!(
            Appearance::Dark
                .text_input_style(FONT_SIZE_TEXT_BOX)
                .content,
            TextInputContent::Text
        );
    }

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
