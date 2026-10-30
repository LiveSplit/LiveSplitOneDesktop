//! Text-input canvas painting from one explicitly prepared geometry frame.
//!
//! The preparation child shapes text and resolves scroll/caret/adornment bounds;
//! this module paints those results in chrome, label, selection/text, caret and
//! control order, then retains the same paragraph/geometry for hit testing. Editing
//! and native IME policy stay outside. Callers supply matching input/style/fonts;
//! canvas save/clip state is restored before returning the retained layout.

use crate::{
    FontContext,
    drawing::draw_round_rect_stroke,
    text_input::{
        SelectionAppearance, TextInput, TextInputLayout, TextInputProps, TextInputStyle,
        geometry::{align_secret_editing_rect, offset_rect},
        layout::TextInputContentLayout,
        text::utf8_range_to_utf16,
    },
};
use prepare::{PreparedTextInput, TextPaint};
use skia_safe::{
    Canvas, Color, Paint, PaintStyle, Point, Rect,
    paint::{Cap, Join},
    textlayout::{RectHeightStyle, RectWidthStyle},
};
use std::ops::Range;

#[cfg(test)]
mod geometry_tests;
mod prepare;
#[cfg(test)]
mod tests;

// Logical pixels: the active composition clause uses the existing heavier line.
const PREEDIT_UNDERLINE_HEIGHT: f32 = 1.0;
const ACTIVE_PREEDIT_UNDERLINE_HEIGHT: f32 = 2.0;

/// Paint and retain a matching text layout. Preparation updates horizontal scroll
/// only; editing state and caller style remain unchanged. Temporary paragraphs
/// are moved rather than cloned, and the final text paragraph owns hit-test data.
pub fn draw_text_input(
    canvas: &Canvas,
    fonts: &FontContext,
    input: &mut TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
) -> TextInputLayout {
    let prepared = prepare::prepare(fonts, input, style, props);
    draw_chrome(canvas, style, props);

    if let Some(label) = &prepared.adornments.label {
        label.paragraph.paint(canvas, label.origin);
    }

    let clip_save_count = prepared.geometry.clip.map(|rect| {
        let save_count = canvas.save();
        canvas.clip_rect(rect, None, true);
        save_count
    });
    draw_selection(canvas, input, style, &prepared, props.selection);

    match &prepared.paint {
        TextPaint::Text { inline_preview } => {
            prepared
                .text
                .paragraph
                .paint(canvas, prepared.geometry.origin);

            if let Some(preview) = inline_preview {
                preview.paragraph.paint(canvas, preview.origin);
            }

            draw_preedit(canvas, input, style, &prepared);
        }
        TextPaint::Placeholder(placeholder) => {
            placeholder.paragraph.paint(canvas, placeholder.origin)
        }
    }

    if let Some(rect) = prepared.caret.as_ref().and_then(|caret| caret.visible_rect) {
        let mut caret_paint = Paint::default();
        caret_paint.set_anti_alias(true);
        caret_paint.set_color(style.colors.text);
        canvas.draw_rect(rect, &caret_paint);
    }

    if let Some(save_count) = clip_save_count {
        canvas.restore_to_count(save_count);
    }

    if let Some(trailing) = &prepared.adornments.trailing_text {
        trailing.paragraph.paint(canvas, trailing.origin);
    }

    draw_controls(canvas, style, &prepared);
    TextInputLayout::new(
        props.outer_rect,
        TextInputContentLayout {
            bounds: prepared.geometry.bounds,
            origin: prepared.geometry.origin,
            paragraph: prepared.text.paragraph,
            ime_cursor_area: prepared.caret.map(|caret| caret.area),
        },
        style.line_height(),
        style.caret_width,
        prepared.adornments.spin_buttons,
        prepared.adornments.suggestion_button,
    )
}

fn draw_chrome(canvas: &Canvas, style: &TextInputStyle, props: TextInputProps<'_>) {
    let border_width = if props.focused {
        style.focused_border_width
    } else {
        style.border_width
    };

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_style(PaintStyle::Stroke);
    border.set_stroke_width(border_width);
    border.set_color(if style.invalid {
        style.colors.invalid_border
    } else if props.focused {
        style.colors.focused_border
    } else {
        style.colors.border
    });

    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(style.colors.fill);

    canvas.draw_round_rect(
        props.outer_rect,
        style.border_radius,
        style.border_radius,
        &fill,
    );

    draw_round_rect_stroke(
        canvas,
        props.outer_rect,
        style.border_radius,
        border_width,
        &border,
    );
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
    let range = utf8_range_to_utf16(&prepared.text.display_text, prepared.text.selection.clone());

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

    let start = prepared.text.selection.start;

    draw_preedit_underline(
        canvas,
        prepared,
        start..start + preedit.text.len(),
        style.colors.preedit_text,
        PREEDIT_UNDERLINE_HEIGHT,
    );

    if let Some(range) = &prepared.text.active_preedit_range {
        draw_preedit_underline(
            canvas,
            prepared,
            range.clone(),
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

fn draw_controls(canvas: &Canvas, style: &TextInputStyle, prepared: &PreparedTextInput) {
    if let Some(buttons) = prepared.adornments.spin_buttons {
        let mut divider = Paint::default();
        divider.set_anti_alias(false);
        divider.set_color(style.colors.border);

        canvas.draw_rect(
            Rect::from_xywh(
                buttons.decrement_rect.right.round(),
                buttons.decrement_rect.top,
                1.0,
                buttons.decrement_rect.height(),
            ),
            &divider,
        );

        canvas.draw_rect(
            Rect::from_xywh(
                buttons.increment_rect.left.round(),
                buttons.increment_rect.top,
                1.0,
                buttons.increment_rect.height(),
            ),
            &divider,
        );

        draw_spin_symbol(
            canvas,
            buttons.decrement_rect,
            SpinSymbol::Minus,
            if buttons.decrement_enabled {
                style.colors.text
            } else {
                style.colors.placeholder
            },
        );

        draw_spin_symbol(
            canvas,
            buttons.increment_rect,
            SpinSymbol::Plus,
            if buttons.increment_enabled {
                style.colors.text
            } else {
                style.colors.placeholder
            },
        );
    }

    if let Some(rect) = prepared.adornments.suggestion_button {
        let mut divider = Paint::default();
        divider.set_anti_alias(false);
        divider.set_color(style.colors.border);

        canvas.draw_rect(
            Rect::from_xywh(rect.left.round(), rect.top, 1.0, rect.height()),
            &divider,
        );

        draw_suggestion_symbol(canvas, rect, style.colors.text);
    }
}

fn draw_suggestion_symbol(canvas: &Canvas, rect: Rect, color: Color) {
    let center_x = rect.center_x();
    let center_y = rect.center_y();
    let half_width = (rect.width() * 0.14).max(3.0);
    let half_height = (rect.height() * 0.09).max(2.0);

    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(2.0);
    paint.set_stroke_cap(Cap::Round);
    paint.set_stroke_join(Join::Round);

    canvas.draw_line(
        Point::new(center_x - half_width, center_y - half_height),
        Point::new(center_x, center_y + half_height),
        &paint,
    );

    canvas.draw_line(
        Point::new(center_x, center_y + half_height),
        Point::new(center_x + half_width, center_y - half_height),
        &paint,
    );
}

enum SpinSymbol {
    Minus,
    Plus,
}

fn draw_spin_symbol(canvas: &Canvas, rect: Rect, symbol: SpinSymbol, color: Color) {
    let center_x = (rect.left + rect.width() * 0.5).round();
    let center_y = (rect.top + rect.height() * 0.5).round();
    let arm_length = ((rect.width().min(rect.height()) * 0.2).round()).max(3.0);

    let mut paint = Paint::default();
    paint.set_anti_alias(false);
    paint.set_color(color);

    canvas.draw_rect(
        Rect::from_xywh(
            (center_x - arm_length).round(),
            center_y,
            arm_length * 2.0 + 1.0,
            1.0,
        ),
        &paint,
    );

    if matches!(symbol, SpinSymbol::Plus) {
        canvas.draw_rect(
            Rect::from_xywh(
                center_x,
                (center_y - arm_length).round(),
                1.0,
                arm_length * 2.0 + 1.0,
            ),
            &paint,
        );
    }
}
