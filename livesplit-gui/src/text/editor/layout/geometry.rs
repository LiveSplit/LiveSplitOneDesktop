//! Text-input placement and caret rectangles shared by painting and navigation.
//!
//! Owns shaped-paragraph geometry, not editing, canvas painting or native IME.
//! Callers supply valid display-text boundaries and the paragraph shaped for that
//! text; returned rectangles use paragraph-local or explicit logical coordinates.

use crate::{
    graphics::{Rect, text::TextDirection},
    text::{
        editor::{TextInputCaption, TextInputProps, TextInputSingleLineAlign, TextInputStyle},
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

// Logical pixels between a numeric stepper and the value it edits.
const SPIN_BUTTON_GAP: f32 = 6.0;

/// How much of a single-line field's row its inline controls reserve, decided
/// before any text is shaped. The reserved widths set the text's insets and
/// the pointer area; where each control is drawn is decided separately when
/// the controls are placed.
///
/// A numeric field's spin buttons reserve a section at each end of the row:
/// decrement on the left, increment on the right. A suggestion button, or a
/// status mark standing in for it on a field without a caption, reserves the
/// right end in place of the increment section. A caller-owned button's
/// width is reserved at the right in addition to that section. Multiline
/// fields have neither spin nor suggestion sections.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ControlSections {
    /// Each spin section's width, its gap to the text included, or zero.
    pub(crate) spin: f32,
    /// The suggestion slot's width, or zero.
    pub(crate) suggestion: f32,
    /// Whether a status mark occupies the suggestion slot rather than the
    /// caption's corner.
    pub(crate) inline_status: bool,
    /// The caller-owned button's width.
    trailing_button: f32,
}

impl ControlSections {
    /// `caption_status` says whether a status mark has the caption's corner
    /// (see [`CaptionStatus::for_caption`]).
    pub(crate) fn new(
        style: &TextInputStyle,
        props: &TextInputProps<'_>,
        multiline: bool,
        caption_status: bool,
    ) -> Self {
        let spin_button_width = if props.spin_buttons.is_some() && !multiline {
            (style.text_font_size + style.padding_y * 2.0).max(MIN_CONTROL_WIDTH)
        } else {
            0.0
        };

        let spin = if spin_button_width > 0.0 {
            spin_button_width + SPIN_BUTTON_GAP
        } else {
            0.0
        };

        // A field with an internal caption keeps progress above the editable row.
        // Without a caption, status temporarily replaces the arrow in its slot.
        let inline_status = props.status.is_some() && !caption_status;
        let suggestion = if !multiline && (props.suggestion_button || inline_status) {
            suggestion_slot_width(
                style,
                props.outer_rect.width() - props.trailing_button_width,
            )
        } else {
            0.0
        };

        Self {
            spin,
            suggestion,
            inline_status,
            trailing_button: props.trailing_button_width,
        }
    }

    /// The section at the right end, left of the caller's button: the
    /// suggestion slot where there is one, otherwise the increment section.
    fn right_section(&self) -> f32 {
        if self.suggestion > 0.0 {
            self.suggestion
        } else {
            self.spin
        }
    }

    /// The text's distance from the row's left edge.
    pub(crate) fn text_left_inset(&self, style: &TextInputStyle) -> f32 {
        if self.spin > 0.0 {
            self.spin + style.padding_x
        } else {
            style.padding_x
        }
    }

    /// The text's distance from the row's right edge, before any suffix.
    pub(crate) fn text_right_inset(&self, style: &TextInputStyle) -> f32 {
        let right_section = self.right_section();

        self.trailing_button
            + if right_section > 0.0 {
                right_section + style.padding_x
            } else if self.trailing_button > 0.0 {
                // Inline controls include their own padding. Adding textbox padding
                // as well would leave a second, unnecessary gap before the icon.
                0.0
            } else {
                style.padding_x
            }
    }

    /// The width all controls take at the right end. Suffix text is not a
    /// control and stays part of the text body.
    pub(crate) fn trailing_controls_width(&self) -> f32 {
        self.trailing_button + self.right_section()
    }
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
