//! Color editing surfaces shared by standalone and embedded pickers. The caller
//! supplies the bounds, draft and theme colors and retains all input state.

use crate::{
    color_model::{ColorValue, hsv_to_rgb},
    drawing,
    graphics::{Canvas, Color, Paint, Point, RRect, Rect, paint::Style},
};

pub(crate) fn draw_saturation_value(
    canvas: &Canvas,
    gradient_rect: Rect,
    hsv: (f32, f32, f32),
    cursor_outline: Color,
) {
    let (h, s, v) = hsv;
    let (hue_r, hue_g, hue_b) = hsv_to_rgb(h, 1.0, 1.0);

    let mut hue_fill = Paint::default();
    hue_fill.set_anti_alias(true);
    hue_fill.set_color(ColorValue::new(hue_r, hue_g, hue_b, 1.0).to_color());
    canvas.draw_rect(gradient_rect, &hue_fill);
    draw_horizontal_alpha_gradient(canvas, gradient_rect, Color::WHITE, 1.0, 0.0);
    draw_vertical_alpha_gradient(canvas, gradient_rect, Color::BLACK, 0.0, 1.0);

    let cursor_center = Point::new(
        gradient_rect.left + s * gradient_rect.width(),
        gradient_rect.top + (1.0 - v) * gradient_rect.height(),
    );

    let mut cursor_outer = Paint::default();
    cursor_outer.set_anti_alias(true);
    cursor_outer.set_style(Style::Stroke);
    cursor_outer.set_stroke_width(2.0);
    cursor_outer.set_color(cursor_outline);
    canvas.draw_circle(cursor_center, 6.0, &cursor_outer);
    let mut cursor_inner = Paint::default();
    cursor_inner.set_anti_alias(true);
    cursor_inner.set_style(Style::Stroke);
    cursor_inner.set_stroke_width(1.0);
    cursor_inner.set_color(Color::WHITE);
    canvas.draw_circle(cursor_center, 5.0, &cursor_inner);
}

pub(crate) fn draw_checkerboard_rounded(
    canvas: &Canvas,
    rect: Rect,
    cell_size: f32,
    light: Color,
    dark: Color,
) {
    let radius = rect.height() * 0.5;
    let save_count = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    drawing::draw_checkerboard(canvas, rect, cell_size, light, dark);
    canvas.restore_to_count(save_count);
}

pub(crate) fn draw_hue_slider(canvas: &Canvas, rect: Rect) {
    let colors = [
        Color::from_rgb(255, 0, 0),
        Color::from_rgb(255, 255, 0),
        Color::from_rgb(0, 255, 0),
        Color::from_rgb(0, 255, 255),
        Color::from_rgb(0, 0, 255),
        Color::from_rgb(255, 0, 255),
        Color::from_rgb(255, 0, 0),
    ];
    let positions = [
        0.0,
        1.0 / 6.0,
        2.0 / 6.0,
        3.0 / 6.0,
        4.0 / 6.0,
        5.0 / 6.0,
        1.0,
    ];

    draw_linear_gradient_rounded(
        canvas,
        rect,
        Point::new(rect.left, rect.center_y()),
        Point::new(rect.right, rect.center_y()),
        &colors,
        Some(&positions),
    );
}

pub(crate) fn draw_alpha_color_slider(canvas: &Canvas, rect: Rect, color: ColorValue) {
    let colors = [
        color.with_alpha(0.0).to_color(),
        color.with_alpha(1.0).to_color(),
    ];
    let positions = [0.0, 1.0];

    draw_linear_gradient_rounded(
        canvas,
        rect,
        Point::new(rect.left, rect.center_y()),
        Point::new(rect.right, rect.center_y()),
        &colors,
        Some(&positions),
    );
}

fn draw_horizontal_alpha_gradient(
    canvas: &Canvas,
    rect: Rect,
    color: Color,
    start_alpha: f32,
    end_alpha: f32,
) {
    let colors = [
        Color::from_argb(
            (start_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
        Color::from_argb(
            (end_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
    ];
    let positions = [0.0, 1.0];

    draw_linear_gradient_rect(
        canvas,
        rect,
        Point::new(rect.left, rect.center_y()),
        Point::new(rect.right, rect.center_y()),
        &colors,
        Some(&positions),
    );
}

fn draw_vertical_alpha_gradient(
    canvas: &Canvas,
    rect: Rect,
    color: Color,
    start_alpha: f32,
    end_alpha: f32,
) {
    let colors = [
        Color::from_argb(
            (start_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
        Color::from_argb(
            (end_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
    ];
    let positions = [0.0, 1.0];

    draw_linear_gradient_rect(
        canvas,
        rect,
        Point::new(rect.center_x(), rect.top),
        Point::new(rect.center_x(), rect.bottom),
        &colors,
        Some(&positions),
    );
}

pub(crate) fn draw_linear_gradient_rect<const N: usize>(
    canvas: &Canvas,
    rect: Rect,
    start: Point,
    end: Point,
    colors: &[Color; N],
    positions: Option<&[f32; N]>,
) {
    drawing::draw_linear_gradient_rect(canvas, rect, (start, end), colors, positions, true);
}

fn draw_linear_gradient_rounded<const N: usize>(
    canvas: &Canvas,
    rect: Rect,
    start: Point,
    end: Point,
    colors: &[Color; N],
    positions: Option<&[f32; N]>,
) {
    let radius = rect.height() * 0.5;
    let save_count = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    draw_linear_gradient_rect(canvas, rect, start, end, colors, positions);
    canvas.restore_to_count(save_count);
}
