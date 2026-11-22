//! Horizontal slider geometry and thumb painting used by scalar and color
//! controls. The caller supplies the logical track bounds and colors. The
//! thumb center stays inside both ends even on a narrow surface.

use crate::graphics::{Canvas, Color, Paint, Point, Rect, paint::Style};

// A seven-point radius leaves room to distinguish the thumb from a thin track.
const SLIDER_KNOB_RADIUS: f32 = 7.0;

pub(crate) fn slider_value_to_x(rect: Rect, value: f32) -> f32 {
    let inset = SLIDER_KNOB_RADIUS.min(rect.width() * 0.5);
    let available_width = (rect.width() - inset * 2.0).max(0.0);
    rect.left + inset + value.clamp(0.0, 1.0) * available_width
}

pub(crate) fn slider_x_to_value(rect: Rect, x: f32) -> f32 {
    let inset = SLIDER_KNOB_RADIUS.min(rect.width() * 0.5);
    let min_x = rect.left + inset;
    let max_x = rect.right - inset;
    let available_width = (max_x - min_x).max(0.0);

    if available_width <= f32::EPSILON {
        0.0
    } else {
        ((x - min_x) / available_width).clamp(0.0, 1.0)
    }
}

pub(crate) fn draw_slider_knob(
    canvas: &Canvas,
    center: Point,
    fill_color: Color,
    border_color: Color,
) {
    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(fill_color);
    canvas.draw_circle(center, SLIDER_KNOB_RADIUS, &fill);

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_style(Style::Stroke);
    border.set_stroke_width(1.5);
    border.set_color(border_color);
    canvas.draw_circle(center, SLIDER_KNOB_RADIUS, &border);
}
