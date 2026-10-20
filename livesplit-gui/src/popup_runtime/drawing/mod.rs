//! Shared popup paragraph construction and panel/chrome painting.
//!
//! Callers supply text, colors, geometry and fonts; this module does not manage
//! input, popup state or window creation. Existing platform chrome decisions are
//! delegated to the platform popup facade so native appearance stays intact.

use crate::{
    FontContext,
    platform::popup::{popup_border_enabled, popup_panel_radius, popup_shadow_enabled},
};
use skia_safe::{
    Canvas, Color, Paint, Rect,
    paint::Style,
    textlayout::{Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle},
};

#[cfg(test)]
mod tests;

pub(crate) fn build_paragraph(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    color: Color,
    width: f32,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    let mut text_style = TextStyle::new();
    text_style.set_font_size(font_size);
    text_style.set_color(color);
    text_style.set_font_families(font_families);
    paragraph_style.set_text_style(&text_style);

    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    builder.push_style(&text_style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));
    paragraph
}

pub(crate) fn draw_popup_shadow(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    color: Color,
    focusable: bool,
) {
    if !popup_shadow_enabled(focusable) {
        return;
    }

    let mut shadow = Paint::default();
    shadow.set_anti_alias(true);
    shadow.set_color(color);
    draw_popup_panel_shape(canvas, rect, radius, &shadow);
}

pub(crate) fn draw_popup_panel_fill(canvas: &Canvas, rect: Rect, radius: f32, paint: &Paint) {
    draw_popup_panel_shape(canvas, rect, radius, paint);
}

fn draw_popup_panel_shape(canvas: &Canvas, rect: Rect, radius: f32, paint: &Paint) {
    let radius = popup_panel_radius(radius);

    if radius > 0.0 {
        canvas.draw_round_rect(rect, radius, radius, paint);
    } else {
        canvas.draw_rect(rect, paint);
    }
}

pub(crate) fn draw_popup_border(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    border_width: f32,
    color: Color,
    focusable: bool,
) {
    if !popup_border_enabled(focusable) || border_width <= 0.0 {
        return;
    }

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_style(Style::Stroke);
    border.set_stroke_width(border_width);
    border.set_color(color);
    draw_popup_panel_shape(canvas, rect, radius, &border);
}

pub(crate) fn draw_divider(canvas: &Canvas, width: f32, y: f32, color: Color) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    canvas.draw_rect(Rect::from_xywh(0.0, y, width, 1.0), &paint);
}
