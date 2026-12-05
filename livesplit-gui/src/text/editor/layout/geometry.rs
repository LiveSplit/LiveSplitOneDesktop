//! Text-input placement and caret rectangles shared by painting and navigation.
//!
//! Owns shaped-paragraph geometry, not editing, canvas painting or native IME.
//! Callers supply valid display-text boundaries and the paragraph shaped for that
//! text; returned rectangles use paragraph-local or explicit logical coordinates.

use crate::{
    graphics::{Rect, text::TextDirection},
    text::{
        editor::{TextInputCaption, TextInputSingleLineAlign, TextInputStyle},
        paragraph::Paragraph,
    },
};

// Logical pixels between an internal label and the editable row. Measurement and
// preparation share this gap so the reported height agrees with actual placement.
pub(crate) const LABEL_TO_TEXT_GAP: f32 = 10.0;

// Logical pixels of spacing and minimum target width for inline controls.
const SUGGESTION_BUTTON_GAP: f32 = 6.0;
pub(crate) const MIN_CONTROL_WIDTH: f32 = 16.0;

/// The arrow and the status above it share this column, even before any
/// suggestions arrive. Keep room for the text at narrow widths.
pub(crate) fn suggestion_slot_width(style: &TextInputStyle, width: f32) -> f32 {
    let natural = (style.text_font_size + style.padding_y * 2.0).max(MIN_CONTROL_WIDTH)
        + SUGGESTION_BUTTON_GAP;
    let available = (width - style.padding_x * 2.0 - 1.0).max(0.0);
    natural.min(available)
}

/// Snap the horizontal edges identically in both rows at fractional positions.
pub(crate) fn trailing_slot(right: f32, width: f32, top: f32, bottom: f32) -> Rect {
    Rect::new((right - width).round(), top, right.round(), bottom)
}

/// Caption measurement uses the logical width; paint and hit testing then
/// snap its edges at the field's actual position, just like the arrow below.
#[derive(Clone, Copy)]
pub(crate) struct CaptionStatus {
    pub(crate) width: f32,
    height: f32,
}

impl CaptionStatus {
    pub(crate) fn for_caption(
        caption: TextInputCaption<'_>,
        style: &TextInputStyle,
        width: f32,
    ) -> Option<Self> {
        caption.label()?;
        Some(Self {
            width: suggestion_slot_width(style, width),
            height: style.label_font_size + 2.0 * style.padding_y.min(LABEL_TO_TEXT_GAP),
        })
    }

    pub(crate) fn rect(self, bounds: Rect) -> Rect {
        trailing_slot(
            bounds.right,
            self.width,
            bounds.top,
            (bounds.top + self.height).min(bounds.bottom),
        )
    }
}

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
    direction: TextDirection,
) -> f32 {
    let max_x = visible_text_bounds.right - paragraph_width - right_inset;

    if max_x <= text_bounds.left {
        return text_bounds.left;
    }

    match align {
        TextInputSingleLineAlign::Start => match direction {
            TextDirection::LTR => text_bounds.left,
            TextDirection::RTL => max_x,
        },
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
