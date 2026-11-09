//! Cached label shaping, metrics and paint-paragraph construction for core scenes.
//!
//! Owns label sharing/measurement and the existing shaping, ellipsis, painted
//! baseline and outline/gradient bounds. Font selection belongs to resources and
//! scene owns drawing order. Callers use the parent's UI-thread resource storage;
//! metrics are rebuilt only through the existing label create/update operations.

use crate::scene_renderer::{RendererFont, RendererLabel, RendererLabelData};
use livesplit_core::rendering::{Label as RendererLabelTrait, SharedOwnership};
use livesplit_gui::graphics::{
    Paint, Rect,
    text::{FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle},
};
use std::rc::Rc;

const UNBOUNDED_LAYOUT_WIDTH: f32 = 100_000.0;

impl SharedOwnership for RendererLabel {
    fn share(&self) -> Self {
        self.clone()
    }
}

impl RendererLabelTrait for RendererLabel {
    fn width(&self, scale: f32) -> f32 {
        self.0.width * scale
    }

    fn width_without_max_width(&self, scale: f32) -> f32 {
        self.0.width_without_max_width * scale
    }

    fn vertical_bounds(&self, scale: f32) -> [f32; 2] {
        self.0.vertical_bounds.map(|bound| bound * scale)
    }
}

pub fn label_bounds(label: &RendererLabelData) -> ([f32; 2], [f32; 2]) {
    (
        [label.bounds.top, label.bounds.bottom],
        [label.bounds.left, label.bounds.right],
    )
}

fn label_shader_bounds(width: f32, text_style: &TextStyle) -> Rect {
    let metrics = text_style.font_metrics();

    // livesplit-core's text renderers build label gradients from the font's
    // top / bottom metrics and the label advance width, not from the tight
    // glyph bounds of the specific string. That keeps the timer gradient
    // visually consistent between the large main time and the smaller
    // fractional part.
    Rect::new(0.0, metrics.top, width, metrics.bottom)
}

fn painted_label_baseline(paragraph: &mut Paragraph) -> f32 {
    // The backend may round a glyph run's baseline when painting while its
    // reported alphabetic baseline stays unrounded (with Skia, 0.8125 versus a
    // painted 1.0 for 8bitoperator JVE). Our unit-sized labels amplify that
    // difference when scaled, moving a size-64 timer down by 12 pixels.
    //
    // Use the baseline the first line is actually painted at instead of
    // duplicating rounding rules or measuring glyph ink bounds. This also
    // follows the fonts selected during shaping and avoids making the baseline
    // depend on the characters in the label. Query it only when rebuilding a
    // cached label, not on every frame or shadow draw.
    //
    // Whitespace-only paragraphs may have no painted run. Their baseline
    // cannot move visible pixels, so retain the reported metric as a fallback.
    sanitize_label_metric(
        paragraph
            .painted_baseline()
            .unwrap_or_else(|| paragraph.alphabetic_baseline()),
    )
}

fn label_vertical_bounds(paragraph: &mut Paragraph) -> [f32; 2] {
    // Core's auto-fit needs the actual outlines relative to the painted baseline,
    // not the font-wide metrics used by gradients. Raster glyph bounds at our
    // unit font size are rounded to pixels, so measure the unrounded paths from
    // the shaped runs (including fallback fonts and glyph positioning) instead.
    // Cache this when building the label; querying bounds each frame is then free
    // of shaping or outline extraction. Use the full paragraph so truncation and
    // its ellipsis cannot change the height recommendation.
    let baseline = painted_label_baseline(paragraph);
    paragraph
        .glyph_outline_vertical_bounds()
        .map_or([0.0; 2], |[top, bottom]| {
            [top - baseline, bottom - baseline]
        })
}

pub fn build_label(text: &str, font: &RendererFont, max_width: Option<f32>) -> RendererLabel {
    if text.is_empty() {
        return RendererLabel(Rc::new(RendererLabelData {
            text: String::new(),
            text_style: font.text_style.clone(),
            font_collection: font.font_collection.clone(),
            max_width: None,
            width: 0.0,
            width_without_max_width: 0.0,
            vertical_bounds: [0.0; 2],
            bounds: Rect::new_empty(),
            baseline: 0.0,
        }));
    }

    let mut unconstrained =
        layout_paragraph(text, &font.text_style, &font.font_collection, None, None);
    let width_without_max_width = sanitize_label_metric(unconstrained.longest_line());
    let vertical_bounds = label_vertical_bounds(&mut unconstrained);
    let effective_max_width = max_width.filter(|max_width| width_without_max_width > *max_width);

    let mut displayed = layout_paragraph(
        text,
        &font.text_style,
        &font.font_collection,
        effective_max_width,
        None,
    );

    let width = sanitize_label_metric(displayed.longest_line());
    // Core positions text by its baseline; Paragraph::paint takes a layout
    // origin. Convert using the painted baseline, keeping gradient bounds
    // separate because they describe the font's color range, not placement.
    let baseline = painted_label_baseline(&mut displayed);

    let bounds = label_shader_bounds(width, &font.text_style);

    RendererLabel(Rc::new(RendererLabelData {
        text: text.to_owned(),
        text_style: font.text_style.clone(),
        font_collection: font.font_collection.clone(),
        max_width: effective_max_width,
        width,
        width_without_max_width,
        vertical_bounds,
        bounds,
        baseline,
    }))
}

fn sanitize_label_metric(metric: f32) -> f32 {
    if metric.is_finite() {
        metric.max(0.0)
    } else {
        0.0
    }
}

pub fn build_render_paragraph(label: &RendererLabelData, paint: &Paint) -> Paragraph {
    layout_paragraph(
        &label.text,
        &label.text_style,
        &label.font_collection,
        label.max_width,
        Some(paint),
    )
}

fn layout_paragraph(
    text: &str,
    text_style: &TextStyle,
    font_collection: &FontCollection,
    max_width: Option<f32>,
    foreground_paint: Option<&Paint>,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();

    if max_width.is_some() {
        paragraph_style.set_max_lines(Some(1));
        paragraph_style.set_ellipsis("…");
    }

    let mut style = text_style.clone();

    if let Some(foreground_paint) = foreground_paint {
        style.set_foreground_paint(foreground_paint);
    }

    let mut builder = ParagraphBuilder::new(&paragraph_style, font_collection.clone());
    builder.push_style(&style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(max_width.unwrap_or(UNBOUNDED_LAYOUT_WIDTH).max(0.0));
    paragraph
}
