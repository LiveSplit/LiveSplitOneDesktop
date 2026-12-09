//! The portable engine's text: glyphs, selection, composition and caret.

use crate::{
    graphics::{
        Canvas, Color, Paint, Rect,
        text::{LineMetrics, RectHeightStyle, RectWidthStyle, TextStyle},
    },
    text::{
        boundaries::utf8_range_to_utf16,
        editor::{
            SelectionAppearance, TextInput, TextInputProps, TextInputStyle,
            composition::Underline,
            layout::geometry::{align_secret_editing_rect, offset_rect},
            render::{
                glyphs::Composition,
                prepare::{PreparedTextInput, TextPaint},
            },
        },
        paragraph::{Paragraph, ParagraphBuilder, line_right_limit},
    },
};
use std::ops::Range;

// Logical pixels: the active composition clause uses the existing heavier line.
const PREEDIT_UNDERLINE_HEIGHT: f32 = 1.0;
const ACTIVE_PREEDIT_UNDERLINE_HEIGHT: f32 = 2.0;
/// Logical pixels trimmed from each end of a clause, as in Blink's
/// StyleableMarkerPainter::PaintUnderline. Two adjacent clauses with the
/// same line style must still have a visible break between them.
const CLAUSE_UNDERLINE_INSET: f32 = 1.0;

/// The selection, then the glyphs and composition over it. A placeholder
/// shows no text of the field's own.
pub(crate) fn draw_text(
    canvas: &Canvas,
    input: &TextInput,
    style: &TextInputStyle,
    prepared: &PreparedTextInput,
    selection: SelectionAppearance,
) {
    draw_selection(canvas, input, style, prepared, selection);
    if let Some(preedit) = input.preedit() {
        let start = input.selection_range().start;
        for clause in &preedit.clauses {
            if let Some(color) = clause.style.background {
                let mut paint = Paint::default();
                paint.set_color(color);
                let bytes = start + clause.range.start..start + clause.range.end;
                let units = utf8_range_to_utf16(&prepared.text.display_text, bytes);
                for glyphs in prepared.text.paragraph.get_rects_for_range(
                    units,
                    RectHeightStyle::Tight,
                    RectWidthStyle::Tight,
                ) {
                    canvas.draw_rect(editing_rect(prepared, glyphs.rect), &paint);
                }
            }
        }
    }

    if let TextPaint::Text { .. } = &prepared.paint {
        prepared
            .text
            .paragraph
            .paint(canvas, prepared.geometry.origin);
        draw_preedit(canvas, input, style, prepared);
    }
}

/// Where `add_runs` puts the field's styled runs: a paragraph builder, or
/// a recorder in tests, which check the styles the field actually emits.
pub(crate) trait Runs {
    /// Append `text` in `style`.
    fn run(&mut self, style: &TextStyle, text: &str);
}

impl Runs for ParagraphBuilder {
    fn run(&mut self, style: &TextStyle, text: &str) {
        self.push_style(style);
        self.add_text(text);
        self.pop();
    }
}

/// Add the field's text to the paragraph as runs: an active composition in
/// its own style, or the selection in the matching foreground where the
/// style asks for one. Returns where the composition and its cursor sit in
/// the displayed text.
pub(crate) fn add_runs(
    runs: &mut impl Runs,
    input: &TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
    base_text_style: &TextStyle,
    display_text: &str,
) -> Composition {
    let selection = input.selection_range();
    let preedit_display_range = input.preedit().map(|preedit| {
        selection.start..(selection.start + preedit.text.len()).min(display_text.len())
    });
    let preedit_cursor_range = input.preedit().and_then(|preedit| {
        preedit.cursor.hint().map(|(begin, end)| {
            let begin = (selection.start + begin).min(display_text.len());
            let end = (selection.start + end).min(display_text.len());
            begin..end
        })
    });
    let mut run = |style: &TextStyle, text: &str| {
        runs.run(style, input.presentation_text(text).as_ref());
    };

    if let Some(preedit) = input.preedit() {
        run(base_text_style, &input.text()[..selection.start]);
        let ordinary = run_style(base_text_style, preedit_color(style));
        let mut offset = 0;
        // Only split shaping runs where the foreground actually changes.
        // Underline-only clause boundaries must preserve shaping across them.
        for clause in &preedit.clauses {
            if let Some(color) = clause.style.text {
                if offset < clause.range.start {
                    run(&ordinary, &preedit.text[offset..clause.range.start]);
                }
                run(
                    &run_style(base_text_style, color),
                    &preedit.text[clause.range.clone()],
                );
                offset = clause.range.end;
            }
        }
        if offset < preedit.text.len() {
            run(&ordinary, &preedit.text[offset..]);
        }
        run(base_text_style, &input.text()[selection.end..]);
    } else if let Some(selected_color) = style
        .colors
        .selected_text
        .filter(|_| props.selection != SelectionAppearance::Hidden && input.has_selection())
    {
        // Shape the selection as another run in the same paragraph. This keeps
        // glyph metrics, hit testing and bidi order identical and adds no second
        // paragraph or per-frame readback. Presentation hides secret text just
        // as it does for the ordinary and IME paths.
        run(base_text_style, &display_text[..selection.start]);
        run(
            &run_style(base_text_style, selected_color),
            &display_text[selection.clone()],
        );
        run(base_text_style, &display_text[selection.end..]);
    } else {
        run(base_text_style, display_text);
    }

    Composition {
        display: preedit_display_range,
        cursor: preedit_cursor_range,
    }
}

/// The composition's text style: the composition color, or the error color
/// with the rest of a rejected value.
fn preedit_color(style: &TextInputStyle) -> Color {
    if style.invalid {
        style.colors.invalid_text
    } else {
        style.colors.preedit_text
    }
}

/// A run of the field's text in `color`: the base style with only its color
/// changed, so its font, features and locale (a secret's mask) stay the same.
fn run_style(base_text_style: &TextStyle, color: Color) -> TextStyle {
    let mut text_style = base_text_style.clone();
    text_style.set_color(color);
    text_style
}

/// The caret, over everything else in the text area, while the focused field
/// shows an insertion point. Native-document compositions use the ordinary
/// blink phase. An event-based cursor hint owns its selection or steady caret.
pub(crate) fn draw_caret(
    canvas: &Canvas,
    input: &TextInput,
    style: &TextInputStyle,
    prepared: &PreparedTextInput,
    props: TextInputProps<'_>,
) {
    let Some(caret) = &prepared.caret else {
        return;
    };

    let shown = props.focused
        && (!input.has_selection() || input.preedit().is_some())
        && active_preedit_range(input, prepared).is_none()
        && (input
            .preedit()
            .and_then(|preedit| preedit.cursor.hint())
            .is_some()
            || props.caret_visible);
    if shown {
        let mut caret_paint = Paint::default();
        caret_paint.set_anti_alias(true);
        caret_paint.set_color(style.colors.text);
        canvas.draw_rect(caret.rect, &caret_paint);
    }
}

/// The visual selection supplied by an event-based preedit cursor hint.
/// It is relative to the composition replacing the field selection.
fn active_preedit_range(input: &TextInput, prepared: &PreparedTextInput) -> Option<Range<usize>> {
    let (begin, end) = input.preedit()?.cursor.hint()?;
    let start = input.selection_range().start;
    let length = prepared.text.display_text.len();
    let range = (start + begin).min(length)..(start + end).min(length);
    (!range.is_empty()).then_some(range)
}

fn editing_rect(prepared: &PreparedTextInput, rect: Rect) -> Rect {
    align_secret_editing_rect(
        offset_rect(rect, prepared.geometry.origin.x, prepared.geometry.origin.y),
        prepared.geometry.secret_line_bounds,
    )
}

fn draw_selection(
    canvas: &Canvas,
    input: &TextInput,
    style: &TextInputStyle,
    prepared: &PreparedTextInput,
    selection: SelectionAppearance,
) {
    if selection == SelectionAppearance::Hidden
        || !input.has_selection()
        || input.preedit().is_some()
    {
        return;
    }

    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(match selection {
        SelectionAppearance::Active => style.colors.selection,
        SelectionAppearance::Inactive => style.colors.unfocused_selection,
        SelectionAppearance::Hidden => return,
    });
    // Without a composition the displayed text is the field's own text.
    let range = utf8_range_to_utf16(&prepared.text.display_text, input.selection_range());

    for_each_selection_rect(&prepared.text.paragraph, range, |rect| {
        canvas.draw_rect(editing_rect(prepared, rect), &paint);
    });
}

/// Visit each visible fragment of a UTF-16 selection in paragraph coordinates.
fn for_each_selection_rect(
    paragraph: &Paragraph,
    range: Range<usize>,
    mut visit: impl FnMut(Rect),
) {
    // Max gives all runs on a line the same vertical bounds, even if the
    // tallest run is unselected. Resolve metrics and wrap clipping once for
    // adjacent fragments to avoid repeated native queries during paint.
    let boxes = paragraph.get_rects_for_range(range, RectHeightStyle::Max, RectWidthStyle::Tight);
    for fragments in
        boxes.chunk_by(|a, b| a.rect.top == b.rect.top && a.rect.bottom == b.rect.bottom)
    {
        let first = fragments[0].rect;
        let line = line_at_y(paragraph, first.center_y());
        let (top, bottom) = line.map_or((first.top, first.bottom), |line| {
            // The font box can differ fractionally from the allocated height.
            // Use the rounded line edges so adjacent highlights meet.
            let bottom = line.baseline + line.descent;
            ((bottom - line.height) as f32, bottom as f32)
        });

        // Multiline fields have no horizontal canvas clip. Limit hanging
        // whitespace at a soft wrap just as the caret after it is limited.
        let right = line_right_limit(paragraph, line.map(|line| line.line_number));
        for fragment in fragments {
            let rect = Rect::new(
                fragment.rect.left,
                top,
                fragment.rect.right.min(right),
                bottom,
            );
            if rect.right > rect.left {
                visit(rect);
            }
        }
    }
}

fn draw_preedit(
    canvas: &Canvas,
    input: &TextInput,
    style: &TextInputStyle,
    prepared: &PreparedTextInput,
) {
    let Some(preedit) = input.preedit() else {
        return;
    };

    let start = input.selection_range().start;

    let has_clauses = !preedit.clauses.is_empty();
    let underline = |range, color, height, line| {
        draw_preedit_underline(canvas, prepared, range, color, height, line, has_clauses);
    };

    if has_clauses {
        let mut at = 0;
        for clause in &preedit.clauses {
            if at < clause.range.start {
                underline(
                    start + at..start + clause.range.start,
                    style.colors.preedit_text,
                    PREEDIT_UNDERLINE_HEIGHT,
                    Underline::Solid,
                );
            }
            let color = clause.style.line.unwrap_or(if clause.style.target {
                style.colors.preedit_background
            } else {
                style.colors.preedit_text
            });
            let height = if clause.style.bold || clause.style.target {
                ACTIVE_PREEDIT_UNDERLINE_HEIGHT
            } else {
                PREEDIT_UNDERLINE_HEIGHT
            };
            underline(
                start + clause.range.start..start + clause.range.end,
                color,
                height,
                clause.style.underline,
            );
            at = clause.range.end;
        }
        if at < preedit.text.len() {
            underline(
                start + at..start + preedit.text.len(),
                style.colors.preedit_text,
                PREEDIT_UNDERLINE_HEIGHT,
                Underline::Solid,
            );
        }
        return;
    }

    underline(
        start..start + preedit.text.len(),
        style.colors.preedit_text,
        PREEDIT_UNDERLINE_HEIGHT,
        Underline::Solid,
    );

    if let Some(range) = active_preedit_range(input, prepared) {
        underline(
            range,
            style.colors.preedit_background,
            ACTIVE_PREEDIT_UNDERLINE_HEIGHT,
            Underline::Solid,
        );
    }
}

fn draw_preedit_underline(
    canvas: &Canvas,
    prepared: &PreparedTextInput,
    range: Range<usize>,
    color: Color,
    height: f32,
    line: Underline,
    has_clauses: bool,
) {
    if line == Underline::None {
        return;
    }
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    let range = utf8_range_to_utf16(&prepared.text.display_text, range);

    let height_style = if has_clauses {
        RectHeightStyle::Max
    } else {
        RectHeightStyle::Tight
    };
    let mut boxes =
        prepared
            .text
            .paragraph
            .get_rects_for_range(range, height_style, RectWidthStyle::Tight);
    if has_clauses && boxes.len() > 1 {
        // Font fallback and bidi can split one clause into several boxes.
        // Trim each contiguous visual fragment once. Keep disjoint fragments
        // and wrapped lines separate, without allocating a second box list.
        boxes.sort_unstable_by(|a, b| {
            a.rect
                .top
                .total_cmp(&b.rect.top)
                .then(a.rect.left.total_cmp(&b.rect.left))
        });
        boxes.dedup_by(|next, prev| {
            if next.rect.top == prev.rect.top
                && next.rect.bottom == prev.rect.bottom
                && next.rect.left <= prev.rect.right
            {
                prev.rect.right = prev.rect.right.max(next.rect.right);
                true
            } else {
                false
            }
        });
    }
    for text_box in boxes {
        let mut rect = editing_rect(prepared, text_box.rect);
        if has_clauses {
            rect.left += CLAUSE_UNDERLINE_INSET;
            rect.right -= CLAUSE_UNDERLINE_INSET;
            if rect.right <= rect.left {
                continue;
            }
        }

        let underline = Rect::from_xywh(
            rect.left,
            (rect.bottom - height).max(rect.top),
            if has_clauses {
                rect.width()
            } else {
                rect.width().max(1.0)
            },
            height,
        );

        if line == Underline::Solid {
            canvas.draw_rect(underline, &paint);
        } else {
            draw_pattern(canvas, underline, height, line, &mut paint);
        }
    }
}

/// Bound patterned drawing to the clip even for very long scrolled fields.
/// Pattern lengths are multiples of stroke thickness, in logical pixels.
fn draw_pattern(canvas: &Canvas, rect: Rect, height: f32, line: Underline, paint: &mut Paint) {
    let Some(clip) = canvas.local_clip_bounds() else {
        return;
    };
    let mut visible = rect;
    if !visible.intersect(clip) {
        return;
    }
    let length = match line {
        Underline::Dot => height,
        Underline::Dash => 3.0 * height,
        Underline::Wave => 2.0 * height,
        _ => return,
    };
    let period = length + height;
    let first = ((visible.left - rect.left) / period).floor() as usize;
    let last = ((visible.right - rect.left) / period).ceil() as usize;
    paint.set_stroke_width(height);
    for index in first..last {
        let x = rect.left + index as f32 * period;
        if line == Underline::Wave {
            let mid = (x + period * 0.5).min(rect.right);
            canvas.draw_line((x, rect.bottom), (mid, rect.top), paint);
            canvas.draw_line(
                (mid, rect.top),
                ((x + period).min(rect.right), rect.bottom),
                paint,
            );
        } else {
            canvas.draw_rect(
                Rect::from_xywh(x, rect.top, length.min(rect.right - x), height),
                paint,
            );
        }
    }
}

/// The line of `paragraph` whose vertical extent contains `y`, or the
/// nearest one, in logarithmic time.
fn line_at_y(paragraph: &Paragraph, y: f32) -> Option<LineMetrics> {
    let mut low = 0;
    let mut high = paragraph.line_number().checked_sub(1)?;

    while low < high {
        let middle = low + (high - low) / 2;
        let metrics = paragraph.get_line_metrics_at(middle)?;

        let bottom = metrics.baseline + metrics.descent;
        if (bottom as f32) < y {
            low = middle + 1;
        } else if ((bottom - metrics.height) as f32) < y {
            return Some(metrics);
        } else {
            high = middle;
        }
    }

    paragraph.get_line_metrics_at(low)
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::text::{
            FontContext, FontMgr, ParagraphStyle, RectHeightStyle, RectWidthStyle, TextAlign,
            TextStyle,
        },
        text::{
            boundaries::utf8_range_to_utf16,
            editor::render::glyphs::portable::for_each_selection_rect, paragraph::ParagraphBuilder,
        },
    };

    #[test]
    fn selection_uses_visual_line_bounds() {
        // Baselines and descents come from single-precision layout.
        const TOLERANCE: f32 = 0.0001;
        // The last paragraph has its own layout because its base direction changes.
        let text = "LiveSplit 日本語 한글 🏁 timer\nאבג";
        let fonts = FontContext::new(FontMgr::new());
        let mut regular = TextStyle::new();
        regular
            .set_font_families(&["Fira Sans"])
            .set_font_size(14.0);
        // Make the flag taller even on systems whose fallback fonts happen
        // to have similar metrics. The second line uses only the regular size.
        let mut tall = regular.clone();
        tall.set_font_size(28.0);
        let mut style = ParagraphStyle::new();
        style.set_text_style(&regular);
        let mut builder =
            ParagraphBuilder::directed(&style, fonts.collection(), text, None, TextAlign::Start);
        let (before, after) = text.split_once('🏁').unwrap();
        builder.add_text(before);
        builder.push_style(&tall).add_text("🏁").pop();
        builder.add_text(after);
        let mut paragraph = builder.build();
        paragraph.layout(1000.0);

        // Wrap just the last word, regardless of which fallback fonts are installed.
        let start = text.find("timer").unwrap();
        let timer = utf8_range_to_utf16(text, start..start + "timer".len());
        let word = paragraph.get_rects_for_range(
            timer.clone(),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        )[0];
        paragraph.layout(word.rect.left.ceil());
        let lines = paragraph.get_line_metrics();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1].start_index, timer.start);
        assert!(lines[0].height > lines[1].height);
        let second_top = lines[0].height as f32;
        let third_top = second_top + lines[1].height as f32;

        for selected in ["Split 日本語 한글 🏁 ti", "Split", "本語 한", "er\nאב"] {
            let start = text.find(selected).unwrap();
            let range = utf8_range_to_utf16(text, start..start + selected.len());
            let tight: Vec<_> = paragraph
                .get_rects_for_range(range.clone(), RectHeightStyle::Tight, RectWidthStyle::Tight)
                .into_iter()
                .filter(|glyphs| glyphs.rect.width() > 0.0)
                .collect();
            let mut rects = Vec::new();
            for_each_selection_rect(&paragraph, range, |rect| rects.push(rect));
            assert!(!rects.is_empty());
            assert_eq!(rects.len(), tight.len());

            for (rect, glyphs) in rects.iter().zip(tight) {
                assert_eq!(
                    (rect.left, rect.right),
                    (glyphs.rect.left, glyphs.rect.right)
                );
                let center = glyphs.rect.center_y();
                let bounds = if center < second_top {
                    (0.0, second_top)
                } else if center < third_top {
                    (second_top, third_top)
                } else {
                    (third_top, paragraph.height())
                };
                assert!(
                    (rect.top - bounds.0).abs() < TOLERANCE
                        && (rect.bottom - bounds.1).abs() < TOLERANCE,
                    "selection {selected:?}: {rect:?}, expected vertical bounds {bounds:?}",
                );
            }
        }
    }
}
