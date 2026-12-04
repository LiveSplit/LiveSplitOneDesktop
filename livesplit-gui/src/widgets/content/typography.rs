//! Paragraph construction and intrinsic/wrapped text measurement for widgets.
//!
//! Callers supply text, font resources, styling and logical width. This module owns
//! no widget state or cache; paragraph resources are shared by the supplied context.

use crate::{
    FontContext,
    appearance::styles::NumberSpacing,
    graphics::{
        Color,
        text::{FontStyle, Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign, TextStyle},
    },
    widgets::Measure,
};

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
    let style = make_text_style(font_size, font_families, color);
    // FontStyle encodes weight and slant together; setting them separately would
    // overwrite each other, so we must combine them in a single call.
    aligned_run(
        fonts,
        text,
        width,
        text_align,
        style,
        font_style(italic_hint, bold_hint),
    )
}

pub(crate) fn font_style(italic: bool, bold: bool) -> FontStyle {
    match (italic, bold) {
        (true, true) => FontStyle::bold_italic(),
        (true, false) => FontStyle::italic(),
        (false, true) => FontStyle::bold(),
        (false, false) => FontStyle::normal(),
    }
}

pub(crate) fn numeric_readout(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    families: &[&str],
    color: Color,
    width: f32,
) -> Paragraph {
    let mut style = make_text_style(font_size, families, color);
    NumberSpacing::Tabular.apply(&mut style);
    aligned_run(
        fonts,
        text,
        width,
        TextAlign::Right,
        style,
        FontStyle::normal(),
    )
}

fn aligned_run(
    fonts: &FontContext,
    text: &str,
    width: f32,
    align: TextAlign,
    mut style: TextStyle,
    font_style: FontStyle,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_align(align);
    paragraph_style.set_text_style(&style);
    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    style.set_font_style(font_style);
    builder.push_style(&style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));
    paragraph
}

/// The ellipsis that ends a single-line label cut short by
/// [`build_ellipsized_line`]: one typographic character, so it is shaped and
/// measured as one glyph instead of three periods.
const ELLIPSIS: &str = "\u{2026}";

/// Lays `text` out as one line no wider than `width`, ending in an ellipsis
/// when it does not fit, for labels whose box has no room for further lines.
///
/// Text that fits keeps its full width. A width too narrow for even the
/// ellipsis leaves the line empty or lets the ellipsis overhang, depending on
/// the backend, so callers that cannot spare the overhang clip to their box.
pub fn build_ellipsized_line(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    color: Color,
    width: f32,
) -> Paragraph {
    let text_style = make_text_style(font_size, font_families, color);
    single_line(fonts, text, &text_style, Some(width), None)
}

/// Shape one line at its natural width. Its owner can measure it or clip it
/// at paint time without reshaping when the available width changes.
pub(crate) fn intrinsic_line(fonts: &FontContext, text: &str, style: &TextStyle) -> Paragraph {
    single_line(fonts, text, style, None, None)
}

/// Leave one logical pixel past the rounded width so summing control edges
/// cannot truncate the last glyph when a parent grants the requested size.
pub(crate) fn intrinsic_size(paragraph: &Paragraph) -> Measure {
    Measure {
        width: paragraph.longest_line().ceil() + 1.0,
        height: paragraph.height(),
    }
}

pub(crate) fn single_line(
    fonts: &FontContext,
    text: &str,
    style: &TextStyle,
    ellipsis_width: Option<f32>,
    align: Option<TextAlign>,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    if let Some(align) = align {
        paragraph_style.set_text_align(align);
    }
    paragraph_style.set_text_style(style).set_max_lines(Some(1));
    if ellipsis_width.is_some() {
        paragraph_style.set_ellipsis(ELLIPSIS);
    }
    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    builder.push_style(style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(ellipsis_width.map_or(f32::INFINITY, |w| w.max(0.0)));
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
) -> Measure {
    if text.is_empty() {
        return Measure::default();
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

    Measure {
        width: intrinsic_size(&intrinsic).width.min(effective_width),
        height: paragraph.height(),
    }
}

pub(crate) fn make_text_style(font_size: f32, font_families: &[&str], color: Color) -> TextStyle {
    let mut style = TextStyle::new();
    style.set_font_size(font_size);
    style.set_color(color);
    style.set_font_families(font_families);
    style
}
