//! Cached label shaping, metrics and paint-paragraph construction for core scenes.
//!
//! Owns label sharing/measurement and the existing shaping, ellipsis, painted
//! baseline and outline/gradient bounds. Font selection belongs to resources and
//! scene owns drawing order. Callers use the parent's UI-thread resource storage;
//! metrics are rebuilt only through the existing label create/update operations.

use crate::scene_renderer::{RendererFont, RendererLabel, RendererLabelData};
use livesplit_core::rendering::{FillShader, Label as RendererLabelTrait, SharedOwnership};
use livesplit_gui::graphics::{
    Paint, Rect,
    text::{FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle},
};
use std::{cell::RefCell, rc::Rc};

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

fn label_vertical_bounds(paragraph: &mut Paragraph, baseline: f32) -> [f32; 2] {
    // Core's auto-fit needs the actual outlines relative to the painted baseline,
    // not the font-wide metrics used by gradients. Raster glyph bounds at our
    // unit font size are rounded to pixels, so measure the unrounded paths from
    // the shaped runs (including fallback fonts and glyph positioning) instead.
    // Cache this when building the label; querying bounds each frame is then free
    // of shaping or outline extraction. Use the full paragraph so truncation and
    // its ellipsis cannot change the height recommendation.
    paragraph
        .glyph_outline_vertical_bounds()
        .map_or([0.0; 2], |[top, bottom]| {
            [top - baseline, bottom - baseline]
        })
}

/// Measure the full text for auto-fit and the displayed text for drawing. The
/// paint for either drawing pass is supplied later by the scene.
pub fn build_label(text: &str, font: &RendererFont, max_width: Option<f32>) -> RendererLabel {
    if text.is_empty() {
        return RendererLabel(Rc::new(RendererLabelData {
            foreground: PaintedParagraph::default(),
            shadow: PaintedParagraph::default(),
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
    let full_baseline = painted_label_baseline(&mut unconstrained);
    let vertical_bounds = label_vertical_bounds(&mut unconstrained, full_baseline);
    let effective_max_width = max_width.filter(|max_width| width_without_max_width > *max_width);

    // Ellipsis can change both the advance and the painted baseline. For a
    // label that already fits, both metrics came from this exact layout above.
    let (width, baseline) = if let Some(limit) = effective_max_width {
        let mut displayed = layout_paragraph(
            text,
            &font.text_style,
            &font.font_collection,
            Some(limit),
            None,
        );
        (
            sanitize_label_metric(displayed.longest_line()),
            painted_label_baseline(&mut displayed),
        )
    } else {
        (width_without_max_width, full_baseline)
    };

    let bounds = label_shader_bounds(width, &font.text_style);

    RendererLabel(Rc::new(RendererLabelData {
        foreground: PaintedParagraph::default(),
        shadow: PaintedParagraph::default(),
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

/// The last painted paragraph for one pass of an immutable, UI-thread scene label.
/// Native paragraphs include their ink. Keeping foreground and shadow in
/// separate slots lets either change without evicting the other. A replacement
/// label starts with empty slots, so text, width, font and locale are implicit
/// in their lifetime. Gradient coordinates are label-local, and neither backend
/// binds the paragraph to the destination canvas or its transform.
#[derive(Default)]
pub struct PaintedParagraph(RefCell<Option<(FillShader, Rc<Paragraph>)>>);

impl PaintedParagraph {
    /// Build the paint and paragraph only on a miss. The shared handle leaves
    /// the slot free of borrows while the backend draws.
    pub fn get(
        &self,
        label: &RendererLabelData,
        shader: &FillShader,
        paint: impl FnOnce() -> Paint,
    ) -> Rc<Paragraph> {
        if let Some((previous, paragraph)) = &*self.0.borrow()
            && previous == shader
        {
            return paragraph.clone();
        }

        let paragraph = Rc::new(layout_paragraph(
            &label.text,
            &label.text_style,
            &label.font_collection,
            label.max_width,
            Some(&paint()),
        ));
        *self.0.borrow_mut() = Some((*shader, paragraph.clone()));
        paragraph
    }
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
