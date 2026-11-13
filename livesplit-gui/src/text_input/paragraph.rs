//! Text-input paragraph shaping, styles and intrinsic height measurement.
//!
//! Owns font/paragraph construction, not field mutation, canvas painting or native
//! windows. Callers supply their font context, localized text and explicit style;
//! paragraph allocation and shaping retain their existing per-call lifetime.

use crate::{
    FontContext,
    graphics::{
        Color,
        text::{FontStyle, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle},
    },
    text_input::{NumberSpacing, TextInput, TextInputStyle, geometry::LABEL_TO_TEXT_GAP},
};

/// Measure label and displayed-text/placeholder height, including vertical padding.
/// Whitespace-only labels are omitted; single-line text uses the configured shaping
/// width. This does not mutate the input or include caller-owned inline controls.
pub fn measure_text_input_height(
    fonts: &FontContext,
    input: &TextInput,
    style: &TextInputStyle,
    label: &str,
    placeholder: &str,
    outer_width: f32,
) -> f32 {
    let text_width = (outer_width - style.padding_x * 2.0).max(1.0);
    let has_label = !label.trim().is_empty();
    let label_height = if has_label {
        build_paragraph(
            fonts,
            label,
            style.label_font_size,
            style.colors.label,
            text_width,
            false,
            style,
        )
        .height()
    } else {
        0.0
    };

    let display_text = input.display_text();
    let text_height = if display_text.is_empty() {
        if placeholder.is_empty() {
            style.line_height()
        } else {
            build_paragraph(
                fonts,
                placeholder,
                style.text_font_size,
                style.colors.placeholder,
                if input.is_multiline() {
                    text_width
                } else {
                    style.single_line_layout_width
                },
                true,
                style,
            )
            .height()
            .max(style.line_height())
        }
    } else {
        build_paragraph(
            fonts,
            &display_text,
            style.text_font_size,
            style.colors.text,
            if input.is_multiline() {
                text_width
            } else {
                style.single_line_layout_width
            },
            false,
            style,
        )
        .height()
        .max(style.line_height())
    };

    style.padding_y
        + label_height
        + if has_label { LABEL_TO_TEXT_GAP } else { 0.0 }
        + text_height
        + style.padding_y
}

pub(crate) fn build_paragraph(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    color: Color,
    width: f32,
    italic_hint: bool,
    style: &TextInputStyle,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    let text_style = make_text_style(font_size, color, style);
    paragraph_style.set_text_style(&text_style);

    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    let mut run_style = text_style.clone();

    if italic_hint {
        run_style.set_font_style(FontStyle::italic());
    }

    builder.push_style(&run_style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));
    paragraph
}

pub(crate) fn make_text_style(font_size: f32, color: Color, style: &TextInputStyle) -> TextStyle {
    let mut text_style = TextStyle::new();
    text_style.set_font_size(font_size);
    text_style.set_color(color);
    text_style.set_font_families(style.font_families);

    if style.content.number_spacing() == NumberSpacing::Tabular {
        text_style.add_font_feature(TABULAR_NUMBERS_FEATURE, FONT_FEATURE_ON);
    }

    text_style
}

/// The OpenType feature that gives every digit the same advance.
const TABULAR_NUMBERS_FEATURE: &str = "tnum";
/// The value that turns an OpenType feature on.
const FONT_FEATURE_ON: i32 = 1;

#[cfg(test)]
mod tests {
    use crate::{
        FontContext,
        graphics::{Color, text::FontMgr},
        text_input::{TextInputContent, TextInputStyle, paragraph::build_paragraph},
        theme::{Appearance, FONT_SIZE_TEXT_BOX},
    };

    #[test]
    fn tabular_fields_give_every_digit_the_same_width() {
        // The UI font's digits are proportional by default: a 1 is much
        // narrower than a 0, so right-aligned times did not line up and
        // shifted while they were edited.
        const UNBOUNDED_WIDTH: f32 = 1_000.0;
        let fonts = FontContext::new(FontMgr::new());
        let mut style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
        let width = |text: &str, style: &TextInputStyle| {
            build_paragraph(
                &fonts,
                text,
                FONT_SIZE_TEXT_BOX,
                Color::WHITE,
                UNBOUNDED_WIDTH,
                false,
                style,
            )
            .longest_line()
        };

        assert!(width("1111", &style) < width("0000", &style));
        style.content = TextInputContent::Number;
        assert_eq!(width("1111", &style), width("0000", &style));
    }
}
