//! Paragraph construction and intrinsic/wrapped text measurement for widgets.
//!
//! Callers supply text, font resources, styling and logical width. This module owns
//! no widget state or cache; paragraph resources are shared by the supplied context.

use crate::FontContext;
use skia_safe::{
    Color,
    textlayout::{Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign, TextStyle},
};

use super::WidgetMeasure;

// Paragraph building requires several orthogonal parameters (font, color, size,
// layout width, font style hints). Grouping them into a struct would add boilerplate
// at every call site without improving clarity, so we suppress the lint here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_paragraph(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    color: Color,
    width: f32,
    italic_hint: bool,
    bold_hint: bool,
) -> Paragraph {
    build_paragraph_aligned(
        fonts,
        text,
        font_size,
        font_families,
        color,
        width,
        italic_hint,
        bold_hint,
        TextAlign::Left,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_paragraph_aligned(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    color: Color,
    width: f32,
    italic_hint: bool,
    bold_hint: bool,
    text_align: TextAlign,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_align(text_align);
    let text_style = make_text_style(font_size, font_families, color);
    paragraph_style.set_text_style(&text_style);

    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    let mut style = text_style.clone();
    // FontStyle encodes weight and slant together; setting them separately would
    // overwrite each other, so we must combine them in a single call.
    let font_style = match (italic_hint, bold_hint) {
        (true, true) => skia_safe::FontStyle::bold_italic(),
        (true, false) => skia_safe::FontStyle::italic(),
        (false, true) => skia_safe::FontStyle::bold(),
        (false, false) => skia_safe::FontStyle::normal(),
    };
    style.set_font_style(font_style);
    builder.push_style(&style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));
    paragraph
}

pub(crate) fn measure_text(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    max_width: f32,
    italic_hint: bool,
    bold_hint: bool,
) -> WidgetMeasure {
    if text.is_empty() {
        return WidgetMeasure::default();
    }

    let effective_width = max_width.max(1.0);

    // Measure intrinsic width without first constraining the paragraph, otherwise
    // wrapped layout can feed back into the reported width and cause premature wraps.
    let intrinsic = build_paragraph(
        fonts,
        text,
        font_size,
        font_families,
        Color::WHITE,
        100_000.0,
        italic_hint,
        bold_hint,
    );

    let paragraph = build_paragraph(
        fonts,
        text,
        font_size,
        font_families,
        Color::WHITE,
        effective_width,
        italic_hint,
        bold_hint,
    );

    let intrinsic_width = intrinsic.longest_line().ceil() + 1.0;

    WidgetMeasure {
        width: intrinsic_width.min(effective_width),
        height: paragraph.height(),
    }
}

fn make_text_style(font_size: f32, font_families: &[&str], color: Color) -> TextStyle {
    let mut style = TextStyle::new();
    style.set_font_size(font_size);
    style.set_color(color);
    style.set_font_families(font_families);
    style
}
