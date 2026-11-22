//! Text-input placement and caret rectangles shared by painting and navigation.
//!
//! Owns shaped-paragraph geometry, not editing, canvas painting or native IME.
//! Callers supply valid display-text boundaries and the paragraph shaped for that
//! text; returned rectangles use paragraph-local or explicit logical coordinates.

use crate::{
    graphics::{Rect, text::Paragraph},
    text::editor::TextInputSingleLineAlign,
};

// Logical pixels between an internal label and the editable row. Measurement and
// preparation share this gap so the reported height agrees with actual placement.
pub(crate) const LABEL_TO_TEXT_GAP: f32 = 10.0;

pub(crate) fn align_secret_editing_rect(mut rect: Rect, secret_line_bounds: Option<Rect>) -> Rect {
    if let Some(bounds) = secret_line_bounds {
        rect.top = bounds.top;
        rect.bottom = bounds.bottom;
    }

    rect
}

pub(crate) fn secret_text_origin_y(paragraph: &mut Paragraph, text_bounds: Rect) -> f32 {
    // A circle is positioned relative to the font's baseline, not the center
    // of its line box. Center its actual ink instead of adding a fixed offset:
    // shaping may choose a fallback font with different metrics. Every mask
    // character is identical, so measuring the first painted glyph suffices
    // and avoids per-character outline extraction on the rendering path.
    paragraph
        .first_glyph_ink_bounds()
        .map_or(text_bounds.top, |ink| {
            text_bounds.center_y() - ink.center_y()
        })
}

pub(crate) fn aligned_single_line_text_x(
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

pub(crate) fn offset_rect(rect: Rect, dx: f32, dy: f32) -> Rect {
    Rect::from_xywh(rect.left + dx, rect.top + dy, rect.width(), rect.height())
}

pub(crate) fn snap_caret_rect_horizontally(rect: Rect) -> Rect {
    Rect::from_xywh(
        rect.left.round(),
        rect.top,
        rect.width().round().max(1.0),
        rect.height(),
    )
}

pub(crate) fn sanitized_paragraph_width(width: f32) -> f32 {
    if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    }
}

pub(crate) fn adjust_single_line_scroll(
    current_scroll: f32,
    caret_rect: Rect,
    viewport_width: f32,
    content_width: f32,
    scroll_padding: f32,
    caret_width: f32,
) -> f32 {
    let mut scroll = current_scroll.max(0.0);
    let visible_left = caret_rect.left - scroll;
    let visible_right = caret_rect.right - scroll;

    if visible_left < scroll_padding {
        scroll = (caret_rect.left - scroll_padding).max(0.0);
    }

    if visible_right > viewport_width - scroll_padding {
        scroll = (caret_rect.right - (viewport_width - scroll_padding)).max(0.0);
    }

    let max_scroll = (content_width + caret_width + scroll_padding - viewport_width).max(0.0);
    scroll.min(max_scroll)
}
