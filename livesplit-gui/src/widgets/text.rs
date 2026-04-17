use skia_safe::{
    Color, FontMgr,
    textlayout::{FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle},
};

use super::WidgetMeasure;

pub(crate) fn build_paragraph(
    font_manager: &FontMgr,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    color: Color,
    width: f32,
    italic_hint: bool,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    let text_style = make_text_style(font_size, font_families, color);
    paragraph_style.set_text_style(&text_style);

    let mut font_collection = FontCollection::new();
    font_collection.set_default_font_manager(font_manager.clone(), None);
    font_collection.enable_font_fallback();

    let mut builder = ParagraphBuilder::new(&paragraph_style, font_collection);
    let mut style = text_style.clone();
    if italic_hint {
        style.set_font_style(skia_safe::FontStyle::italic());
    }
    builder.push_style(&style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));
    paragraph
}

pub(crate) fn measure_text(
    font_manager: &FontMgr,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    max_width: f32,
    italic_hint: bool,
) -> WidgetMeasure {
    if text.is_empty() {
        return WidgetMeasure::default();
    }

    let effective_width = max_width.max(1.0);

    // Measure intrinsic width without first constraining the paragraph, otherwise
    // wrapped layout can feed back into the reported width and cause premature wraps.
    let intrinsic = build_paragraph(
        font_manager,
        text,
        font_size,
        font_families,
        Color::WHITE,
        100_000.0,
        italic_hint,
    );

    let paragraph = build_paragraph(
        font_manager,
        text,
        font_size,
        font_families,
        Color::WHITE,
        effective_width,
        italic_hint,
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
