//! Shared rectangle geometry, gradients and stroke painting primitives.
//!
//! Callers supply canvas state, geometry and paint. Palette, widget interaction and
//! native presentation belong elsewhere; these helpers inherit the current clip
//! and transform and do not retain resources or alter the caller's paint.

use skia_safe::{Canvas, Color, Color4f, Paint, Point, Rect, TileMode, gradient, paint};

#[cfg(test)]
pub(crate) mod tests;

pub(crate) fn inset_rect(rect: Rect, inset: f32) -> Rect {
    Rect::from_xywh(
        rect.left + inset,
        rect.top + inset,
        (rect.width() - inset * 2.0).max(0.0),
        (rect.height() - inset * 2.0).max(0.0),
    )
}

/// Paints a rectangle inset by half the supplied stroke width.
///
/// The caller configures the paint's stroke style and width; this helper adjusts
/// geometry only and clamps oversized inset extents to zero. It preserves canvas
/// clip/transform and does not modify the supplied paint.
pub fn draw_rect_stroke(canvas: &Canvas, rect: Rect, stroke_width: f32, paint: &Paint) {
    canvas.draw_rect(inset_rect(rect, stroke_width * 0.5), paint);
}

/// Paint a control outline entirely inside its logical bounds.
///
/// Ordinary borders and keyboard outlines share antialiasing and stroke placement;
/// callers supply theme metrics and the control's own outer corner radius. Keep
/// that shape explicit: a switch track, a square table cell and a rounded action
/// can share a focus treatment without acquiring the same silhouette. Joined
/// controls with open edges retain their specialized path construction.
///
/// A nonpositive width or transparent color suppresses the outline. In particular,
/// zero must not reach Skia as a stroke width: Skia interprets it as a hairline,
/// whereas borderless inline controls use zero to mean no border. No canvas state
/// is changed and no resources are retained or allocated on this drawing path.
pub fn draw_control_outline(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    stroke_width: f32,
    color: Color,
) {
    if stroke_width <= 0.0 || color.a() == 0 {
        return;
    }

    let mut outline = Paint::default();
    outline.set_anti_alias(true);
    outline.set_style(paint::Style::Stroke);
    outline.set_stroke_width(stroke_width);
    outline.set_color(color);
    draw_round_rect_stroke(canvas, rect, radius, stroke_width, &outline);
}

pub(crate) fn draw_round_rect_stroke(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    stroke_width: f32,
    paint: &Paint,
) {
    let inset = stroke_width * 0.5;

    canvas.draw_round_rect(
        inset_rect(rect, inset),
        (radius - inset).max(0.0),
        (radius - inset).max(0.0),
        paint,
    );
}

/// Paints an antialiased two-color vertical gradient using Skia's default
/// interpolation and clamped endpoints at the rectangle's top and bottom.
///
/// Inherits the canvas clip and transform without changing them. If Skia cannot
/// construct a shader, nothing is drawn; degenerate geometry keeps Skia's behavior.
#[inline]
pub fn draw_vertical_gradient_rect(canvas: &Canvas, rect: Rect, top: Color, bottom: Color) {
    draw_vertical_gradient_rect_with_anti_alias(canvas, rect, top, bottom, true);
}

/// Paints the same clamped vertical gradient with an explicit edge antialias policy.
///
/// Menu toggles disable edge antialiasing to preserve their joined segment seam;
/// callers retain that choice rather than having shared drawing infer widget type.
/// Canvas clip/transform and shader-failure behavior match the default helper.
pub fn draw_vertical_gradient_rect_with_anti_alias(
    canvas: &Canvas,
    rect: Rect,
    top: Color,
    bottom: Color,
    anti_alias: bool,
) {
    draw_linear_gradient_rect(
        canvas,
        rect,
        (
            Point::new(rect.left, rect.top),
            Point::new(rect.left, rect.bottom),
        ),
        &[top, bottom],
        None,
        anti_alias,
    );
}

/// Paint a clamped gradient with caller-owned axes, stops and edge policy.
/// Stop positions, when supplied, must be increasing within zero to one. Their
/// array length matches the colors at compile time. Shader failure draws nothing;
/// canvas clip/transform and caller-owned color data are not changed.
pub(crate) fn draw_linear_gradient_rect<const N: usize>(
    canvas: &Canvas,
    rect: Rect,
    endpoints: (Point, Point),
    colors: &[Color; N],
    positions: Option<&[f32; N]>,
    anti_alias: bool,
) {
    // Unlike the deprecated u32-color wrapper, this bounded stack array avoids
    // allocating a temporary Vec<Color4f> on every control/menu draw. Colors and
    // Gradient only borrow the array until shader creation; no storage is retained.
    let colors = colors.map(color_to_color4f);

    let gradient_colors = gradient::Colors::new(
        &colors,
        positions.map(|p| p.as_slice()),
        TileMode::Clamp,
        None,
    );

    let gradient = gradient::Gradient::new(gradient_colors, gradient::Interpolation::default());
    let Some(shader) = gradient::shaders::linear_gradient(endpoints, &gradient, None) else {
        return;
    };

    let mut paint = Paint::default();
    paint.set_anti_alias(anti_alias);
    paint.set_shader(shader);
    canvas.draw_rect(rect, &paint);
}

fn color_to_color4f(color: Color) -> Color4f {
    Color4f::new(
        f32::from(color.r()) / 255.0,
        f32::from(color.g()) / 255.0,
        f32::from(color.b()) / 255.0,
        f32::from(color.a()) / 255.0,
    )
}

pub(crate) fn draw_checkerboard(
    canvas: &Canvas,
    rect: Rect,
    cell_size: f32,
    light: Color,
    dark: Color,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || cell_size <= 0.0 {
        return;
    }

    let mut light_paint = Paint::default();
    light_paint.set_anti_alias(false);
    light_paint.set_color(light);
    canvas.draw_rect(rect, &light_paint);

    let mut dark_paint = Paint::default();
    dark_paint.set_anti_alias(false);
    dark_paint.set_color(dark);

    let columns = (rect.width() / cell_size).ceil() as i32;
    let rows = (rect.height() / cell_size).ceil() as i32;

    for row in 0..rows {
        for column in 0..columns {
            if (row + column) % 2 == 0 {
                continue;
            }

            canvas.draw_rect(
                Rect::from_xywh(
                    rect.left + column as f32 * cell_size,
                    rect.top + row as f32 * cell_size,
                    cell_size.min(rect.right - (rect.left + column as f32 * cell_size)),
                    cell_size.min(rect.bottom - (rect.top + row as f32 * cell_size)),
                ),
                &dark_paint,
            );
        }
    }
}
