//! The portable engine's text: glyphs, selection, composition and caret.

use crate::{
    graphics::{
        Canvas, Color, Paint, Rect,
        text::{Paragraph, ParagraphBuilder, RectHeightStyle, RectWidthStyle, TextStyle},
    },
    text_input::{
        SelectionAppearance, TextInput, TextInputProps, TextInputStyle,
        geometry::{align_secret_editing_rect, line_right_limit, offset_rect},
        render::{
            glyphs::Composition,
            prepare::{PreparedTextInput, TextPaint},
        },
        text::utf8_range_to_utf16,
    },
};
use std::ops::Range;

// Logical pixels: the active composition clause uses the existing heavier line.
const PREEDIT_UNDERLINE_HEIGHT: f32 = 1.0;
const ACTIVE_PREEDIT_UNDERLINE_HEIGHT: f32 = 2.0;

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
        preedit.cursor.map(|(begin, end)| {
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
        run(
            &run_style(base_text_style, preedit_color(style)),
            &preedit.text,
        );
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
/// shows an insertion point: no selection (a composition replaces it), no
/// highlighted composition clause, and either the blink phase or a cursor the
/// input method placed.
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
        && (input.preedit().and_then(|preedit| preedit.cursor).is_some() || props.caret_visible);
    if shown {
        let mut caret_paint = Paint::default();
        caret_paint.set_anti_alias(true);
        caret_paint.set_color(style.colors.text);
        canvas.draw_rect(caret.rect, &caret_paint);
    }
}

/// The composition clause the input method highlights, in the displayed
/// text. The composition replaces the selection, so it starts where the
/// selection does.
fn active_preedit_range(input: &TextInput, prepared: &PreparedTextInput) -> Option<Range<usize>> {
    let (begin, end) = input.preedit()?.cursor?;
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
    // Selected whitespace hanging at a soft wrap would otherwise be painted
    // past the field, which has no horizontal clip; the caret after it is
    // kept within the same limit. Each box is cut at its own line's limit,
    // which boxes of one line share, so each line's limit is found once.
    let paragraph = &prepared.text.paragraph;
    let mut limit: Option<(usize, f32)> = None;

    for text_box in
        paragraph.get_rects_for_range(range, RectHeightStyle::Tight, RectWidthStyle::Tight)
    {
        let mut rect = text_box.rect;
        let line = line_at_y(paragraph, rect.center_y());
        let right_limit = match (limit, line) {
            (Some((cached, right)), Some(line)) if cached == line => right,
            _ => {
                let right = line_right_limit(paragraph, line);
                limit = line.map(|line| (line, right));
                right
            }
        };
        rect.right = rect.right.min(right_limit);

        if rect.right > rect.left {
            canvas.draw_rect(editing_rect(prepared, rect), &paint);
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

    draw_preedit_underline(
        canvas,
        prepared,
        start..start + preedit.text.len(),
        style.colors.preedit_text,
        PREEDIT_UNDERLINE_HEIGHT,
    );

    if let Some(range) = active_preedit_range(input, prepared) {
        draw_preedit_underline(
            canvas,
            prepared,
            range,
            style.colors.preedit_background,
            ACTIVE_PREEDIT_UNDERLINE_HEIGHT,
        );
    }
}

fn draw_preedit_underline(
    canvas: &Canvas,
    prepared: &PreparedTextInput,
    range: Range<usize>,
    color: Color,
    height: f32,
) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    let range = utf8_range_to_utf16(&prepared.text.display_text, range);

    for text_box in prepared.text.paragraph.get_rects_for_range(
        range,
        RectHeightStyle::Tight,
        RectWidthStyle::Tight,
    ) {
        let rect = editing_rect(prepared, text_box.rect);

        let underline = Rect::from_xywh(
            rect.left,
            (rect.bottom - height).max(rect.top),
            rect.width().max(1.0),
            height,
        );

        canvas.draw_rect(underline, &paint);
    }
}

/// The line of `paragraph` whose vertical extent contains `y`, or the
/// nearest one, in logarithmic time.
fn line_at_y(paragraph: &Paragraph, y: f32) -> Option<usize> {
    let count = paragraph.line_number();
    let mut low = 0;
    let mut high = count;

    while low < high {
        let middle = low + (high - low) / 2;
        let metrics = paragraph.get_line_metrics_at(middle)?;

        if ((metrics.baseline + metrics.descent) as f32) < y {
            low = middle + 1;
        } else {
            high = middle;
        }
    }

    count.checked_sub(1).map(|last| low.min(last))
}
