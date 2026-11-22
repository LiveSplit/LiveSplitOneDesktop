//! Text-input placement and caret rectangles shared by painting and navigation.
//!
//! Owns shaped-paragraph geometry, not editing, canvas painting or native IME.
//! Callers supply valid display-text boundaries and the paragraph shaped for that
//! text; returned rectangles use paragraph-local or explicit logical coordinates.

use crate::{
    graphics::{
        Point, Rect,
        text::{
            Affinity, Paragraph, PositionWithAffinity, RectHeightStyle, RectWidthStyle, TextBox,
            TextDirection,
        },
    },
    text::{
        editor::{
            TextInputSingleLineAlign,
            text::{
                HitOffsets, hit_offsets, next_grapheme_boundary, previous_grapheme_boundary,
                utf8_range_to_utf16, utf8_to_utf16, utf16_to_utf8,
            },
        },
        selection::Hit,
    },
};
use std::ops::Range;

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

/// A caret position in a paragraph's displayed text: a UTF-8 offset and,
/// where that offset is both the end of one visual line and the start of the
/// next (a soft wrap), which of the two the caret belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CaretPosition {
    pub offset: usize,
    pub affinity: Affinity,
}

impl CaretPosition {
    /// A position at the start of the line its offset begins, the usual
    /// side wherever no layout-aware placement chose another.
    pub(crate) fn downstream(offset: usize) -> Self {
        Self {
            offset,
            affinity: Affinity::Downstream,
        }
    }
}

/// Where a caret before the character in `text_box` stands: the box's left
/// edge in a left-to-right run, its right edge in a right-to-left one.
fn leading_edge(text_box: &TextBox) -> f32 {
    match text_box.direct {
        TextDirection::LTR => text_box.rect.left,
        TextDirection::RTL => text_box.rect.right,
    }
}

/// Where a caret after the character in `text_box` stands, the opposite edge.
fn trailing_edge(text_box: &TextBox) -> f32 {
    match text_box.direct {
        TextDirection::LTR => text_box.rect.right,
        TextDirection::RTL => text_box.rect.left,
    }
}

/// The caret at `caret`: before the character that
/// starts there, or after the one that ends there at a line's or the text's
/// end, or at a soft wrap with upstream affinity. A character's
/// leading and trailing edges follow its run's direction, so a caret inside
/// right-to-left text stands where that text is read from, not mirrored.
pub(crate) fn caret_rect_for_display(
    paragraph: &Paragraph,
    display_text: &str,
    caret: CaretPosition,
    fallback_height: f32,
    caret_width: f32,
) -> Rect {
    let CaretPosition {
        offset: display_index,
        affinity,
    } = caret;
    let box_rect = |text_box: &TextBox, x: f32| {
        Rect::from_xywh(
            x,
            text_box.rect.top,
            caret_width,
            text_box.rect.height().max(fallback_height),
        )
    };
    let before_next = || {
        if display_index >= display_text.len() {
            return None;
        }

        let next = next_grapheme_boundary(display_text, display_index);
        let rects = paragraph.get_rects_for_range(
            utf8_range_to_utf16(display_text, display_index..next),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        rects
            .first()
            .map(|text_box| box_rect(text_box, leading_edge(text_box)))
    };
    let after_previous = || {
        if display_index == 0 {
            return None;
        }

        let previous = previous_grapheme_boundary(display_text, display_index);

        // After a hard line break the caret starts the next line.
        if let Some(line) = line_after_break(paragraph, utf8_to_utf16(display_text, display_index))
            && let Some(line_metrics) = paragraph.get_line_metrics_at(line)
        {
            return Some(Rect::from_xywh(
                line_metrics.left as f32,
                (line_metrics.baseline - line_metrics.ascent) as f32,
                caret_width,
                line_metrics.height.max(fallback_height as f64) as f32,
            ));
        }

        let rects = paragraph.get_rects_for_range(
            utf8_range_to_utf16(display_text, previous..display_index),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        rects
            .last()
            .map(|text_box| box_rect(text_box, trailing_edge(text_box)))
    };

    // Downstream, the caret stands before the next character; upstream, at
    // a soft wrap, after the previous one at the end of the earlier line.
    // Either falls back to the other at the text's ends.
    let rect = match affinity {
        Affinity::Downstream => before_next().or_else(after_previous),
        Affinity::Upstream => after_previous().or_else(before_next),
    };
    let mut rect = rect.unwrap_or_else(|| Rect::from_xywh(0.0, 0.0, caret_width, fallback_height));

    // Whitespace at a soft wrap hangs past the layout width rather than
    // wrapping, so a caret after it could stand outside the text box and be
    // clipped. Keep the whole caret left of its line's `line_right_limit`.
    // Only the right edge is limited: every paragraph here is laid out left
    // to right, where whitespace hangs on that side.
    let line = line_at(paragraph, display_text, caret);
    let right_limit = (line_right_limit(paragraph, line) - caret_width).max(0.0);
    let shift = rect.left.min(right_limit) - rect.left;
    rect.left += shift;
    rect.right += shift;
    rect
}

/// The right edge a caret or a selection on `line` of `paragraph` may
/// reach: the layout width, or the right edge of the line's visible text
/// where that overflows the width, as a glyph wider than a narrow box does.
/// Whitespace hanging at a soft wrap, which the renderers lay out past the
/// width, does not count. Blink keeps its caret within the union of its
/// line box and the containing block in the same way
/// (`LocalCaretRectForCaretPosition` in `caret_rect.cc`).
///
/// The visible text is the line's own, so another line's overflow does not
/// widen this one's limit. The paragraph computes it once per layout, so the
/// caret and selection drawn every frame read it without allocating.
pub(crate) fn line_right_limit(paragraph: &Paragraph, line: Option<usize>) -> f32 {
    let width = paragraph.max_width();
    line.and_then(|line| paragraph.visible_line_right(line))
        .map_or(width, |right| width.max(right))
}

/// The line of `paragraph` the caret at `caret` is on. With upstream
/// affinity, a caret at a soft wrap belongs to the earlier line, where that
/// line ends; after a hard line break it starts the next line either way. A
/// caret at the end of the text is on the last line, which after a final
/// line break is the empty line the break opens, where
/// `caret_rect_for_display` draws it.
///
/// Whether a line ends in a hard break comes from the layout, not from the
/// text: the renderer knows every break it recognizes (CR LF and the Unicode
/// line and paragraph separators as well as LF), and a masked value's circles
/// break nothing even where the value has a line break.
pub(crate) fn line_at(
    paragraph: &Paragraph,
    display_text: &str,
    caret: CaretPosition,
) -> Option<usize> {
    let utf16 = utf8_to_utf16(display_text, caret.offset);
    let line = line_containing(paragraph, utf16)?;

    if caret.affinity == Affinity::Upstream && starts_at_soft_wrap(paragraph, line, utf16) {
        return Some(line - 1);
    }

    Some(line)
}

fn starts_at_soft_wrap(paragraph: &Paragraph, line: usize, utf16: usize) -> bool {
    line > 0
        && paragraph
            .get_line_metrics_at(line)
            .is_some_and(|metrics| metrics.start_index == utf16)
        && paragraph
            .get_line_metrics_at(line - 1)
            .is_some_and(|metrics| !metrics.hard_break)
}

impl<P> Hit<P> {
    /// Hit-test once in paragraph-local coordinates. The caller maps UTF-8
    /// offsets into its field value or document block. Only word drags need
    /// the extra line lookup at a soft wrap.
    pub fn in_paragraph(
        paragraph: &Paragraph,
        text: &str,
        point: Point,
        dragging_word: bool,
        position: impl Fn(usize) -> P,
    ) -> Self {
        let hit = paragraph.get_glyph_position_at_coordinate(point);
        let offsets = hit_offsets(text, hit);
        let word = if dragging_word {
            word_drag_offset(paragraph, hit, offsets)
        } else {
            offsets.character
        };
        Self {
            caret: position(offsets.caret),
            affinity: offsets.affinity,
            word: position(word),
        }
    }
}

/// Word drags snap the hit caret to a unit. At a word boundary this is the
/// following unit, even over the trailing half of a glyph. At a soft wrap an
/// upstream hit belongs to the preceding visual line instead (Blink's
/// `SelectionAdjuster::ChooseWordSide`). Hard line ends are handled by `Words`.
fn word_drag_offset(
    paragraph: &Paragraph,
    hit: PositionWithAffinity,
    offsets: HitOffsets,
) -> usize {
    if offsets.affinity == Affinity::Upstream
        && paragraph.line_number() > 1
        && let Ok(utf16) = usize::try_from(hit.position)
        && let Some(line) = line_containing(paragraph, utf16)
        && starts_at_soft_wrap(paragraph, line, utf16)
    {
        offsets.character
    } else {
        offsets.caret
    }
}

/// The line a caret at the UTF-16 offset `utf16` starts because a hard line
/// break ends just before it, if one does and a line follows it.
fn line_after_break(paragraph: &Paragraph, utf16: usize) -> Option<usize> {
    let before = line_containing(paragraph, utf16.checked_sub(1)?)?;
    let metrics = paragraph.get_line_metrics_at(before)?;

    // The last line also counts as hard broken; only a line that ends in
    // break characters, right before the caret, opens another.
    (metrics.hard_break
        && metrics.end_including_newline == utf16
        && metrics.end_index < metrics.end_including_newline)
        .then_some(before + 1)
        .filter(|&line| line < paragraph.line_number())
}

/// The line containing the UTF-16 offset `utf16`: the first one ending
/// after it, or the last line for the text's end, found in the retained
/// line metrics in logarithmic time.
///
/// This uses UTF-16 offsets, like the rest of the caret geometry, rather
/// than the paragraph's UTF-8 lookup: a masked value lays out one circle
/// per UTF-16 unit of the value, so the paragraph's own UTF-8 offsets are
/// not the value's, and only UTF-16 offsets agree between the two. Line
/// ends rather than starts decide, because Skia reports the empty line
/// after a final line break as starting at the break itself.
fn line_containing(paragraph: &Paragraph, utf16: usize) -> Option<usize> {
    let count = paragraph.line_number();
    let mut low = 0;
    let mut high = count;

    while low < high {
        let middle = low + (high - low) / 2;

        if paragraph.get_line_metrics_at(middle)?.end_including_newline <= utf16 {
            low = middle + 1;
        } else {
            high = middle;
        }
    }

    count.checked_sub(1).map(|last| low.min(last))
}

/// Which side of the whitespace at a soft wrap ends the line before it,
/// Blink's distinction between text that needs its trailing space
/// (`ComputedStyle::NeedsTrailingSpace`) and text that collapses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WrapSpace {
    /// Editable text keeps the whitespace a line wraps at: the line ends
    /// after it, where typing continues the next line's first word, and the
    /// caret there is drawn at the end of this line (`AdjustForSoftLineWrap`
    /// in Blink's `visible_units_line.cc`). A click past the line's end lands
    /// in the same place.
    Kept,
    /// Read-only text collapses that whitespace: the line ends at its last
    /// visible character, before the whitespace.
    Collapsed,
}

/// The caret at the start or end of `line`, Blink's logical line boundary.
/// A line ending in a hard break ends before the break. A soft-wrapped line
/// with whitespace at its wrap ends on the side `wrap_space` gives; where it
/// ends exactly where the next line starts, the caret is upstream to stay
/// on this line.
pub(crate) fn line_edge(
    paragraph: &Paragraph,
    display_text: &str,
    line: usize,
    end: bool,
    wrap_space: WrapSpace,
) -> Option<CaretPosition> {
    let metrics = paragraph.get_line_metrics_at(line)?;

    let (index, affinity) = if !end {
        (metrics.start_index, Affinity::Downstream)
    } else if metrics.hard_break {
        (metrics.end_index, Affinity::Downstream)
    } else if metrics.end_excluding_whitespaces == metrics.end_index
        || wrap_space == WrapSpace::Kept
    {
        (metrics.end_index, Affinity::Upstream)
    } else {
        (metrics.end_excluding_whitespaces, Affinity::Downstream)
    };

    Some(CaretPosition {
        offset: utf16_to_utf8(display_text, index),
        affinity,
    })
}

fn is_single_grapheme_range(text: &str, range: &Range<usize>) -> bool {
    if range.start >= range.end || range.end > text.len() {
        return false;
    }

    next_grapheme_boundary(text, range.start) == range.end
}

pub(crate) fn caret_rect_for_range(
    paragraph: &Paragraph,
    display_text: &str,
    preedit_range: Option<Range<usize>>,
    active_range: Option<Range<usize>>,
    caret: CaretPosition,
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
                trailing_edge(text_box),
                text_box.rect.top,
                caret_width,
                text_box.rect.height().max(fallback_height),
            );
        }
    }

    caret_rect_for_display(paragraph, display_text, caret, fallback_height, caret_width)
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

#[cfg(test)]
mod tests {
    use crate::{
        FontContext,
        graphics::text::{
            Affinity, FontMgr, Paragraph, ParagraphBuilder, ParagraphStyle, PositionWithAffinity,
            RectHeightStyle, RectWidthStyle, TextDirection, TextStyle,
        },
        text::editor::{
            geometry::{CaretPosition, caret_rect_for_display, line_at, word_drag_offset},
            text::{hit_offsets, utf8_range_to_utf16},
        },
    };

    #[test]
    fn a_caret_inside_right_to_left_text_stands_at_its_leading_edge() {
        // Hebrew between Latin letters in a left-to-right paragraph, shown as
        // "a GIMEL BET ALEF b": logical order runs right to left inside it.
        let text = "a\u{5D0}\u{5D1}\u{5D2}b";
        let fonts = FontContext::new(FontMgr::new());
        let mut text_style = TextStyle::new();
        text_style.set_font_size(18.0);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(400.0);

        let letter = |range| {
            paragraph.get_rects_for_range(
                utf8_range_to_utf16(text, range),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            )[0]
        };
        let (alef, bet) = (letter(1..3), letter(3..5));
        assert_eq!(alef.direct, TextDirection::RTL);
        assert!(
            bet.rect.right <= alef.rect.left + 0.5,
            "bet shows left of alef"
        );

        // Before BET, after ALEF: between the two letters, not left of BET.
        let caret =
            caret_rect_for_display(&paragraph, text, CaretPosition::downstream(3), 10.0, 1.0);
        assert!((caret.left - bet.rect.right).abs() < 0.5);
        assert!((caret.left - bet.rect.left).abs() > 1.0);

        // After the last Hebrew letter, before "b": GIMEL's trailing edge is
        // its left side, next to "a".
        let gimel = letter(5..7);
        let caret =
            caret_rect_for_display(&paragraph, text, CaretPosition::downstream(7), 10.0, 1.0);
        let b = letter(7..8);
        assert!(
            (caret.left - b.rect.left).abs() < 0.5,
            "before b in the left-to-right run"
        );
        assert!(gimel.rect.left < b.rect.left);
    }

    #[test]
    fn a_caret_beside_a_glyph_wider_than_the_box_stays_beside_it() {
        // A box narrower than its only glyph: the glyph overflows, and the
        // caret after it stands at its right edge, not back at the box.
        let fonts = FontContext::new(FontMgr::new());
        let mut text_style = TextStyle::new();
        text_style.set_font_size(18.0);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text("W");
        let mut paragraph = builder.build();
        paragraph.layout(1.0);

        let glyph =
            paragraph.get_rects_for_range(0..1, RectHeightStyle::Tight, RectWidthStyle::Tight)[0]
                .rect;
        assert!(glyph.right > 2.0, "the glyph overflows");
        let caret =
            caret_rect_for_display(&paragraph, "W", CaretPosition::downstream(1), 10.0, 1.0);
        // As in Blink, the whole caret stays within the line's extent.
        assert!(
            (caret.right - glyph.right).abs() < 0.5,
            "{caret:?} {glyph:?}"
        );
    }

    #[test]
    fn another_line_s_overflow_does_not_widen_this_line_s_limit() {
        // A box wide enough for "i" but not for "W". The first line's spaces
        // hang past the box before the next "i" wraps; the caret after them
        // stays at the box's edge, although the "W" on the last line
        // overflows further.
        let fonts = FontContext::new(FontMgr::new());
        let build = |text: &str, width: f32| {
            let mut text_style = TextStyle::new();
            text_style.set_font_size(18.0);
            let mut paragraph_style = ParagraphStyle::new();
            paragraph_style.set_text_style(&text_style);
            let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
            builder.add_text(text);
            let mut paragraph = builder.build();
            paragraph.layout(width);
            paragraph
        };
        let advance = |text: &str| build(text, 1000.0).longest_line();
        let width = advance("i") + 1.0;
        assert!(advance("W") > width + 2.0, "the W overflows");

        let text = format!("i{}i\nW", " ".repeat(200));
        let paragraph = build(&text, width);
        let after_spaces = CaretPosition {
            offset: 201,
            affinity: Affinity::Upstream,
        };
        let caret = caret_rect_for_display(&paragraph, &text, after_spaces, 10.0, 1.0);
        assert!(caret.right <= width + 0.01, "{caret:?} in {width}");
    }

    /// `text` laid out at `width` with the default font at 18 units.
    #[track_caller]
    fn paragraph(fonts: &FontContext, text: &str, width: f32) -> Paragraph {
        let mut text_style = TextStyle::new();
        text_style.set_font_size(18.0);
        let mut paragraph_style = ParagraphStyle::new();
        paragraph_style.set_text_style(&text_style);
        let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(width);
        paragraph
    }

    /// Assert that the caret at `offset` is on `line` with either affinity,
    /// and is drawn in the same place on that line.
    #[track_caller]
    fn assert_starts_line(paragraph: &Paragraph, text: &str, offset: usize, line: usize) {
        let carets = [Affinity::Downstream, Affinity::Upstream]
            .map(|affinity| CaretPosition { offset, affinity });

        for caret in carets {
            assert_eq!(
                line_at(paragraph, text, caret),
                Some(line),
                "{text:?} at {offset}, {:?}",
                caret.affinity
            );
        }

        let [downstream, upstream] =
            carets.map(|caret| caret_rect_for_display(paragraph, text, caret, 10.0, 1.0));
        assert!(
            (downstream.left - upstream.left).abs() < 0.01
                && (downstream.top - upstream.top).abs() < 0.01,
            "{text:?} at {offset}: {downstream:?} and {upstream:?}"
        );

        let metrics = paragraph.get_line_metrics_at(line).unwrap();
        let top = (metrics.baseline - metrics.ascent) as f32;
        let bottom = (metrics.baseline + metrics.descent) as f32;
        let center = downstream.center_y();
        assert!(
            (top - 0.5..=bottom + 0.5).contains(&center),
            "{text:?} at {offset}: caret at {center}, line {line} spans {top}..{bottom}"
        );
    }

    #[test]
    fn a_caret_after_a_hard_break_starts_the_next_line_either_way() {
        // Upstream only keeps a caret on the line before at a soft wrap. After
        // LF, CRLF and LINE SEPARATOR, also as the last character,
        // both affinities put it at the start of the following line.
        let fonts = FontContext::new(FontMgr::new());

        for (text, breaks) in [
            ("a\nb\n", [2, 4]),
            ("a\r\nb\r\n", [3, 6]),
            ("a\u{2028}b\u{2028}", [4, 8]),
        ] {
            let paragraph = paragraph(&fonts, text, 1000.0);

            for (line, offset) in breaks.into_iter().enumerate() {
                assert_starts_line(&paragraph, text, offset, line + 1);
            }
        }
    }

    #[test]
    fn a_hard_break_right_after_a_soft_wrap_still_starts_its_own_line() {
        let fonts = FontContext::new(FontMgr::new());
        let text = "aaaa aaaa\ncc";
        // Wide enough for one "aaaa" but not two, so the second wraps and its
        // line ends in the break.
        let width = paragraph(&fonts, "aaaa", 1000.0).longest_line() + 1.0;
        let paragraph = paragraph(&fonts, text, width);
        assert_eq!(paragraph.line_number(), 3);

        // At the wrap, upstream stays on the first line.
        let wrap = |affinity| {
            line_at(
                &paragraph,
                text,
                CaretPosition {
                    offset: 5,
                    affinity,
                },
            )
        };
        assert_eq!(wrap(Affinity::Upstream), Some(0));
        assert_eq!(wrap(Affinity::Downstream), Some(1));

        // A word drag uses the caret on both halves of an ordinary glyph.
        // Only the upstream side of the soft wrap belongs to the prior unit.
        for (position, affinity, expected) in [
            (4, Affinity::Upstream, 4),
            (5, Affinity::Upstream, 4),
            (5, Affinity::Downstream, 5),
            (10, Affinity::Upstream, 10),
        ] {
            let hit = PositionWithAffinity { position, affinity };
            assert_eq!(
                word_drag_offset(&paragraph, hit, hit_offsets(text, hit)),
                expected
            );
        }

        // After the break, both start the last line.
        assert_starts_line(&paragraph, text, 10, 2);
    }
}
