//! The portable engine's text: glyphs, selection, composition and caret.

use crate::{
    graphics::{
        Canvas, Color, Paint, Rect,
        text::{ParagraphBuilder, RectHeightStyle, RectWidthStyle, TextStyle},
    },
    text_input::{
        SelectionAppearance, TextInput, TextInputProps, TextInputStyle,
        geometry::{align_secret_editing_rect, offset_rect},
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

/// Add the field's text to the paragraph as runs: an active composition in
/// its own style, or the selection in the matching foreground where the
/// style asks for one. Returns where the composition and its cursor sit in
/// the displayed text.
pub(crate) fn add_runs(
    builder: &mut ParagraphBuilder,
    input: &TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
    base_text_style: &TextStyle,
    display_text: &str,
) -> Composition {
    let preedit_style = run_style(base_text_style, preedit_color(style));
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

    if let Some(preedit) = input.preedit() {
        builder.push_style(base_text_style);

        builder.add_text(
            input
                .presentation_text(&input.text()[..selection.start])
                .as_ref(),
        );

        builder.pop();
        builder.push_style(&preedit_style);
        builder.add_text(input.presentation_text(&preedit.text).as_ref());
        builder.pop();
        builder.push_style(base_text_style);

        builder.add_text(
            input
                .presentation_text(&input.text()[selection.end..])
                .as_ref(),
        );

        builder.pop();
    } else if let Some(selected_color) = style
        .colors
        .selected_text
        .filter(|_| props.selection != SelectionAppearance::Hidden && input.has_selection())
    {
        // Shape the selection as another run in the same paragraph. This keeps
        // glyph metrics, hit testing and bidi order identical and adds no second
        // paragraph or per-frame readback. Presentation hides secret text just
        // as it does for the ordinary and IME paths.
        builder.push_style(base_text_style);

        builder.add_text(
            input
                .presentation_text(&display_text[..selection.start])
                .as_ref(),
        );

        builder.pop();
        let selected_style = run_style(base_text_style, selected_color);
        builder.push_style(&selected_style);

        builder.add_text(
            input
                .presentation_text(&display_text[selection.clone()])
                .as_ref(),
        );

        builder.pop();
        builder.push_style(base_text_style);

        builder.add_text(
            input
                .presentation_text(&display_text[selection.end..])
                .as_ref(),
        );

        builder.pop();
    } else {
        builder.push_style(base_text_style);
        builder.add_text(input.presentation_text(display_text).as_ref());
        builder.pop();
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
pub(crate) fn run_style(base_text_style: &TextStyle, color: Color) -> TextStyle {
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

    for text_box in prepared.text.paragraph.get_rects_for_range(
        range,
        RectHeightStyle::Tight,
        RectWidthStyle::Tight,
    ) {
        canvas.draw_rect(editing_rect(prepared, text_box.rect), &paint);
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
