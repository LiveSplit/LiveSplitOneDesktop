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
    graphics::{
        Canvas, Color, Paint, PaintStyle, PathBuilder, Point, Rect,
        drawing::draw_control_outline,
        paint::{Cap, Join},
    },
    text::editor::{
        TextInput, TextInputLayout, TextInputProps, TextInputStatusMark, TextInputStyle,
    },
};
use prepare::{PreparedTextInput, TextPaint};
use std::f32::consts::TAU;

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
        TextPaint::Empty => {}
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

    if let Some((rect, mark)) = prepared.adornments.status {
        // The same divider the suggestion button has, so replacing one with
        // the other changes only the symbol.
        let mut divider = Paint::default();
        divider.set_anti_alias(false);
        divider.set_color(style.colors.border);

        canvas.draw_rect(
            Rect::from_xywh(rect.left.round(), rect.top, 1.0, rect.height()),
            &divider,
        );

        match mark {
            TextInputStatusMark::Busy { turn } => {
                draw_spinner(canvas, rect, turn, style.colors.text);
            }
            TextInputStatusMark::Failed => {
                draw_warning_sign(canvas, rect, style.colors.invalid_text);
            }
        }
    }
}

/// The radius of a status mark's circle, as a fraction of its slot's smaller
/// side: about the suggestion arrow's size.
const STATUS_MARK_RADIUS: f32 = 0.24;
/// The smallest status mark radius in logical pixels, which keeps it legible
/// in fields with small fonts.
const MIN_STATUS_MARK_RADIUS: f32 = 4.0;
/// Logical stroke width of the status marks, the suggestion arrow's.
const STATUS_MARK_STROKE: f32 = 2.0;
/// The part of a revolution the spinner's arc covers. The gap shows it turn.
const SPINNER_SWEEP: f32 = 0.75;
/// Straight segments approximating the spinner's arc; the graphics facade has
/// no arc primitive, and at this size more segments are indistinguishable.
const SPINNER_SEGMENTS: usize = 24;

fn status_mark_radius(rect: Rect) -> f32 {
    (rect.width().min(rect.height()) * STATUS_MARK_RADIUS).max(MIN_STATUS_MARK_RADIUS)
}

fn status_mark_paint(color: Color) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(STATUS_MARK_STROKE);
    paint.set_stroke_cap(Cap::Round);
    paint.set_stroke_join(Join::Round);
    paint
}

/// An open arc turned `turn` of a revolution clockwise from the top.
fn draw_spinner(canvas: &Canvas, rect: Rect, turn: f32, color: Color) {
    let center = rect.center();
    let radius = status_mark_radius(rect);
    let start = turn.rem_euclid(1.0) * TAU;
    let point = |step: usize| {
        let angle = start + SPINNER_SWEEP * TAU * step as f32 / SPINNER_SEGMENTS as f32;
        // Clockwise on screen from the top: y grows downward.
        Point::new(
            center.x + radius * angle.sin(),
            center.y - radius * angle.cos(),
        )
    };

    let mut builder = PathBuilder::new();
    builder.move_to(point(0));

    for step in 1..=SPINNER_SEGMENTS {
        builder.line_to(point(step));
    }

    canvas.draw_path(&builder.detach(), &status_mark_paint(color));
}

/// A circled exclamation mark.
fn draw_warning_sign(canvas: &Canvas, rect: Rect, color: Color) {
    /// The exclamation mark's stroke from above the center to its gap, and
    /// its dot below the center, as fractions of the radius.
    const STROKE_TOP: f32 = 0.5;
    const STROKE_BOTTOM: f32 = 0.05;
    const DOT: f32 = 0.45;

    let center = rect.center();
    let radius = status_mark_radius(rect);
    let paint = status_mark_paint(color);
    canvas.draw_circle(center, radius, &paint);
    canvas.draw_line(
        Point::new(center.x, center.y - radius * STROKE_TOP),
        Point::new(center.x, center.y + radius * STROKE_BOTTOM),
        &paint,
    );

    // A round-capped point: a zero-length line draws one cap-sized dot.
    let mut dot = paint;
    dot.set_style(PaintStyle::Fill);
    canvas.draw_circle(
        Point::new(center.x, center.y + radius * DOT),
        STATUS_MARK_STROKE * 0.5,
        &dot,
    );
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
