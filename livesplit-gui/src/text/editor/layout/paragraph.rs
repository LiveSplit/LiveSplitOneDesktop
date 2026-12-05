//! Text-input paragraph shaping, styles and intrinsic height measurement.
//!
//! Owns font/paragraph construction, not field mutation, canvas painting or native
//! windows. Callers supply their font context, localized text and explicit style;
//! paragraph allocation and shaping retain their existing per-call lifetime.

use crate::{
    FontContext,
    graphics::{
        Color,
        text::{FontStyle, ParagraphStyle, TextAlign, TextDirection, TextStyle},
    },
    text::{
        editor::{
            TextInput, TextInputCaption, TextInputStyle, layout::geometry::LABEL_TO_TEXT_GAP,
        },
        paragraph::{Paragraph, horizontal},
    },
};

/// Measure label and displayed-text/placeholder height, including vertical padding.
/// Whitespace-only labels are omitted; single-line text uses the configured shaping
/// width. This does not mutate the input or include caller-owned inline controls.
pub fn measure_text_input_height(
    fonts: &FontContext,
    input: &TextInput,
    style: &TextInputStyle,
    caption: TextInputCaption<'_>,
    outer_width: f32,
) -> f32 {
    let text_width = (outer_width - style.padding_x * 2.0).max(1.0);
    let label_space = if let Some(label) = caption.label() {
        build_paragraph(
            fonts,
            label,
            style.label_font_size,
            style.colors.label,
            text_width,
            Run::Adornment,
            style,
        )
        .height()
            + LABEL_TO_TEXT_GAP
    } else {
        0.0
    };

    let display_text = input.display_text();
    let text_height = if display_text.is_empty() {
        if let Some(placeholder) = caption.placeholder() {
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
                Run::hint(input),
                style,
            )
            .height()
            .max(style.line_height())
        } else {
            style.line_height()
        }
    } else {
        build_paragraph(
            fonts,
            // Measure the displayed glyphs. Masked bullets have an LTR base.
            &display_text,
            style.text_font_size,
            style.colors.text,
            if input.is_multiline() {
                text_width
            } else {
                style.single_line_layout_width
            },
            Run::Value(input.writing_direction()),
            style,
        )
        .height()
        .max(style.line_height())
    };

    style.padding_y + label_space + text_height + style.padding_y
}

/// Adornments follow their text direction; an editable value can carry
/// an explicit direction, which measurement and final shaping must share.
pub(crate) enum Run {
    Adornment,
    Hint {
        multiline: bool,
        direction: Option<TextDirection>,
    },
    Value(Option<TextDirection>),
}

impl Run {
    /// The placeholder inherits an explicit field direction even when its
    /// own first strong character points the other way.
    pub(crate) fn hint(input: &TextInput) -> Self {
        Self::Hint {
            multiline: input.is_multiline(),
            direction: input.writing_direction(),
        }
    }
}

/// Multiline paragraphs wrap within the actual field. A single line shapes
/// against a large measuring width, so its physical origin must stay at zero
/// until the caller positions it inside the visible field.
pub(crate) fn field_alignment(multiline: bool) -> TextAlign {
    if multiline {
        TextAlign::Start
    } else {
        TextAlign::Left
    }
}

pub(crate) fn build_paragraph(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    color: Color,
    width: f32,
    run: Run,
    style: &TextInputStyle,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    let text_style = make_text_style(font_size, color, style);
    paragraph_style.set_text_style(&text_style);
    let align = field_alignment(matches!(
        run,
        Run::Hint {
            multiline: true,
            ..
        }
    ));
    paragraph_style.set_text_align(align);
    let base = match run {
        Run::Value(direction) | Run::Hint { direction, .. } => direction,
        Run::Adornment => None,
    };
    let mut builder =
        horizontal::builder(&mut paragraph_style, fonts.collection(), text, base, align);
    let mut run_style = text_style.clone();

    if matches!(run, Run::Hint { .. }) {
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

    style.content.number_spacing().apply(&mut text_style);
    text_style
}

#[cfg(test)]
mod tests {
    use crate::{
        FontContext,
        appearance::theme::{Appearance, FONT_SIZE_TEXT_BOX},
        graphics::{Color, text::FontMgr},
        text::editor::{
            TextInputContent, TextInputStyle,
            layout::paragraph::{Run, build_paragraph},
        },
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
                Run::Adornment,
                style,
            )
            .longest_line()
        };

        assert!(width("1111", &style) < width("0000", &style));
        style.content = TextInputContent::Number;
        assert_eq!(width("1111", &style), width("0000", &style));
    }
}
