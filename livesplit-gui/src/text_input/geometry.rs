//! Text-input placement and caret rectangles shared by painting and navigation.
//!
//! Owns shaped-paragraph geometry, not editing, canvas painting or native IME.
//! Callers supply valid display-text boundaries and the paragraph shaped for that
//! text; returned rectangles use paragraph-local or explicit logical coordinates.

use skia_safe::{
    Rect,
    textlayout::{Paragraph, RectHeightStyle, RectWidthStyle},
};

use super::{
    TextInputSingleLineAlign,
    text::{next_grapheme_boundary, previous_grapheme_boundary, utf8_range_to_utf16},
};

// Logical pixels between an internal label and the editable row. Measurement and
// preparation share this gap so the reported height agrees with actual placement.
pub(super) const LABEL_TO_TEXT_GAP: f32 = 10.0;

pub(super) fn align_secret_editing_rect(mut rect: Rect, secret_line_bounds: Option<Rect>) -> Rect {
    if let Some(bounds) = secret_line_bounds {
        rect.top = bounds.top;
        rect.bottom = bounds.bottom;
    }
    rect
}

pub(super) fn secret_text_origin_y(paragraph: &mut Paragraph, text_bounds: Rect) -> f32 {
    // A circle is positioned relative to the font's baseline, not the center
    // of its line box. Center its actual ink instead of adding a fixed offset:
    // shaping may choose a fallback font with different metrics. Every mask
    // character is identical, so measuring the first painted glyph suffices
    // and avoids per-character outline extraction on the rendering path.
    let mut circle_center = None;
    paragraph.visit(|line, run| {
        if line != 0 || circle_center.is_some() {
            return;
        }
        let Some(run) = run else {
            return;
        };
        let Some(position) = run.positions().first() else {
            return;
        };
        let Some(glyph) = run.glyphs().first() else {
            return;
        };
        let mut bounds = Rect::default();
        run.font().get_bounds(
            std::slice::from_ref(glyph),
            std::slice::from_mut(&mut bounds),
            None,
        );
        if !bounds.is_empty() {
            circle_center = Some(run.origin().y + position.y + bounds.center_y());
        }
    });
    circle_center.map_or(text_bounds.top, |center| text_bounds.center_y() - center)
}

pub(super) fn caret_rect_for_display(
    paragraph: &Paragraph,
    display_text: &str,
    display_index: usize,
    fallback_height: f32,
    caret_width: f32,
) -> Rect {
    if display_index < display_text.len() {
        let next = next_grapheme_boundary(display_text, display_index);
        let rects = paragraph.get_rects_for_range(
            utf8_range_to_utf16(display_text, display_index..next),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        if let Some(text_box) = rects.first() {
            return Rect::from_xywh(
                text_box.rect.left,
                text_box.rect.top,
                caret_width,
                text_box.rect.height().max(fallback_height),
            );
        }
    }

    if display_index > 0 {
        let previous = previous_grapheme_boundary(display_text, display_index);
        if &display_text[previous..display_index] == "\n"
            && let Some(previous_line) = paragraph.get_line_number_at(previous)
            && let Some(line_metrics) = paragraph.get_line_metrics_at(previous_line + 1)
        {
            return Rect::from_xywh(
                line_metrics.left as f32,
                (line_metrics.baseline - line_metrics.ascent) as f32,
                caret_width,
                line_metrics.height.max(fallback_height as f64) as f32,
            );
        }

        let rects = paragraph.get_rects_for_range(
            utf8_range_to_utf16(display_text, previous..display_index),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        if let Some(text_box) = rects.last() {
            return Rect::from_xywh(
                text_box.rect.right,
                text_box.rect.top,
                caret_width,
                text_box.rect.height().max(fallback_height),
            );
        }
    }

    Rect::from_xywh(0.0, 0.0, caret_width, fallback_height)
}

fn is_single_grapheme_range(text: &str, range: &std::ops::Range<usize>) -> bool {
    if range.start >= range.end || range.end > text.len() {
        return false;
    }

    next_grapheme_boundary(text, range.start) == range.end
}

pub(super) fn caret_rect_for_range(
    paragraph: &Paragraph,
    display_text: &str,
    preedit_range: Option<std::ops::Range<usize>>,
    active_range: Option<std::ops::Range<usize>>,
    display_index: usize,
    fallback_height: f32,
    caret_width: f32,
) -> Rect {
    if let Some(preedit_range) = preedit_range.filter(|range| !range.is_empty())
        && active_range
            .as_ref()
            .is_some_and(|range| range.is_empty() && range.start == preedit_range.start)
        && is_single_grapheme_range(display_text, &preedit_range)
    {
        let rects = paragraph.get_rects_for_range(
            utf8_range_to_utf16(display_text, preedit_range),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        if let Some(text_box) = rects.last() {
            return Rect::from_xywh(
                text_box.rect.right,
                text_box.rect.top,
                caret_width,
                text_box.rect.height().max(fallback_height),
            );
        }
    }

    caret_rect_for_display(
        paragraph,
        display_text,
        display_index,
        fallback_height,
        caret_width,
    )
}

pub(super) fn aligned_single_line_text_x(
    text_bounds: Rect,
    visible_text_bounds: Rect,
    paragraph_width: f32,
    right_inset: f32,
    align: TextInputSingleLineAlign,
) -> f32 {
    let max_x = visible_text_bounds.right - paragraph_width - right_inset;

    if max_x <= text_bounds.left {
        return text_bounds.left;
    }

    match align {
        TextInputSingleLineAlign::Start => text_bounds.left,
        TextInputSingleLineAlign::Center => {
            let centered_x =
                text_bounds.left + ((text_bounds.width() - paragraph_width) * 0.5).max(0.0);
            centered_x.min(max_x).max(text_bounds.left)
        }
        TextInputSingleLineAlign::End => max_x.max(text_bounds.left),
    }
}

pub(super) fn offset_rect(rect: Rect, dx: f32, dy: f32) -> Rect {
    Rect::from_xywh(rect.left + dx, rect.top + dy, rect.width(), rect.height())
}

pub(super) fn snap_caret_rect_horizontally(rect: Rect) -> Rect {
    Rect::from_xywh(
        rect.left.round(),
        rect.top,
        rect.width().round().max(1.0),
        rect.height(),
    )
}

pub(super) fn sanitized_paragraph_width(width: f32) -> f32 {
    if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    }
}
