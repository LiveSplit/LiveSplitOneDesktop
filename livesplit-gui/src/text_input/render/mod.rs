//! Text-input canvas painting from one explicitly prepared geometry frame.
//!
//! The preparation child shapes text and resolves scroll/caret/adornment bounds;
//! this module paints those results in chrome, label, selection/text, caret and
//! control order (the glyphs child paints what the editing engine leaves to this
//! canvas), then retains the same paragraph/geometry for hit testing. Editing
//! and native IME policy stay outside. Callers supply matching input/style/fonts;
//! canvas save/clip state is restored before returning the retained layout.

use crate::{
    FontContext,
    drawing::draw_control_outline,
    graphics::{
        Canvas, Color, Paint, PaintStyle, Point, Rect,
        paint::{Cap, Join},
    },
    text_input::{TextInput, TextInputLayout, TextInputProps, TextInputStyle},
};
use prepare::{PreparedTextInput, TextPaint};

#[cfg(test)]
mod geometry_tests;
pub(crate) mod prepare;
// Glyph, selection and caret painting belong to the portable engine.
mod glyphs;
#[cfg(all(test, not(native_text)))]
mod tests;

/// Paint the field and return its layout. The engine's painter decides
/// whether the text itself, its selection, composition and caret come from
/// this canvas (see `glyphs`); everything around them always does.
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

    draw_body_content(canvas, input, style, &prepared, props);

    if let Some(trailing) = &prepared.adornments.trailing_text {
        trailing.paragraph.paint(canvas, trailing.origin);
    }

    draw_controls(canvas, style, &prepared);
    prepared.into_layout(props.outer_rect, style)
}

fn draw_body_content(
    canvas: &Canvas,
    input: &TextInput,
    style: &TextInputStyle,
    prepared: &PreparedTextInput,
    props: TextInputProps<'_>,
) {
    let clip_save_count = prepared.geometry.clip.map(|rect| {
        let save_count = canvas.save();
        canvas.clip_rect(rect, true);
        save_count
    });
    glyphs::draw_text(canvas, input, style, prepared, props.selection);

    match &prepared.paint {
        TextPaint::Text { inline_preview } => {
            if let Some(preview) = inline_preview {
                preview.paragraph.paint(canvas, preview.origin);
            }
        }
        TextPaint::Placeholder(placeholder) => {
            placeholder.paragraph.paint(canvas, placeholder.origin)
        }
    }

    glyphs::draw_caret(canvas, input, style, prepared, props);

    if let Some(save_count) = clip_save_count {
        canvas.restore_to_count(save_count);
    }
}

fn draw_chrome(canvas: &Canvas, style: &TextInputStyle, props: TextInputProps<'_>) {
    let border_width = if props.focused {
        style.focused_border_width
    } else {
        style.border_width
    };

    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(style.colors.fill);

    canvas.draw_round_rect(
        props.outer_rect,
        style.border_radius,
        style.border_radius,
        &fill,
    );

    draw_control_outline(
        canvas,
        props.outer_rect,
        style.border_radius,
        border_width,
        if style.invalid {
            style.colors.invalid_border
        } else if props.focused {
            style.colors.focused_border
        } else {
            style.colors.border
        },
    );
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
