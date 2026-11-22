//! The Skia graphics backend: native canvases, paths, images, raster surfaces
//! and paragraph layout behind the [`crate::graphics`] API.
//!
//! This is the only module (besides presenters that create Skia GPU surfaces)
//! allowed to name `skia_safe`. It converts the graphics module's plain values
//! into Skia's at every call and wraps Skia resources in types with the shared
//! API. Conversions are field copies on the stack; only gradients allocate, in
//! Skia, exactly as direct Skia drawing did.

mod canvas;
mod image;
mod layer;
mod path;
mod surface;
pub(crate) mod text;

use crate::graphics::{
    BlendMode, Color, Color4f, Matrix, Paint, Point, RRect, Rect, Sampling, Shader,
    paint::{Cap, Join, MAX_GRADIENT_STOPS, Style},
};
use skia_safe as sk;

pub use canvas::Canvas;
#[cfg(target_os = "windows")]
pub(crate) use canvas::from_skia_canvas;
pub use image::Image;
pub use layer::CachedLayer;
pub use path::{Path, PathBuilder};
pub(crate) use surface::draw_pixels;
pub use surface::{Pixmap, Surface, surfaces};

fn point(point: Point) -> sk::Point {
    sk::Point::new(point.x, point.y)
}

fn rect(rect: &Rect) -> sk::Rect {
    sk::Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}

fn from_rect(rect: sk::Rect) -> Rect {
    Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}

fn rrect(rrect: &RRect) -> sk::RRect {
    // Upper-left, upper-right, lower-right, lower-left, as both sides order them.
    let radii = rrect.radii().map(point);
    sk::RRect::new_rect_radii(rect(rrect.rect()), &radii)
}

fn color(color: Color) -> sk::Color {
    sk::Color::new(color.into())
}

fn from_color(color: sk::Color) -> Color {
    Color::from_argb(color.a(), color.r(), color.g(), color.b())
}

fn color4f(color: Color4f) -> sk::Color4f {
    sk::Color4f::new(color.r, color.g, color.b, color.a)
}

fn matrix(matrix: &Matrix) -> sk::Matrix {
    sk::Matrix::new_all(
        matrix.scale_x,
        matrix.skew_x,
        matrix.translate_x,
        matrix.skew_y,
        matrix.scale_y,
        matrix.translate_y,
        0.0,
        0.0,
        1.0,
    )
}

fn sampling(sampling: Sampling) -> sk::SamplingOptions {
    match sampling {
        Sampling::Nearest => sk::SamplingOptions::default(),
        Sampling::Linear => sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None),
        Sampling::LinearMipmapLinear => {
            sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::Linear)
        }
    }
}

/// The equivalent Skia paint. Building one is a stack copy plus, for a
/// gradient, Skia's own shader allocation.
fn paint(paint: &Paint) -> sk::Paint {
    let mut native = sk::Paint::new(color4f(paint.color4f()), None);
    native.set_anti_alias(paint.is_anti_alias());
    native.set_style(match paint.style() {
        Style::Fill => sk::PaintStyle::Fill,
        Style::Stroke => sk::PaintStyle::Stroke,
        Style::StrokeAndFill => sk::PaintStyle::StrokeAndFill,
    });
    native.set_stroke_width(paint.stroke_width());
    native.set_stroke_miter(Paint::MITER_LIMIT);
    native.set_stroke_cap(match paint.stroke_cap() {
        Cap::Butt => sk::paint::Cap::Butt,
        Cap::Round => sk::paint::Cap::Round,
        Cap::Square => sk::paint::Cap::Square,
    });
    native.set_stroke_join(match paint.stroke_join() {
        Join::Miter => sk::paint::Join::Miter,
        Join::Round => sk::paint::Join::Round,
        Join::Bevel => sk::paint::Join::Bevel,
    });
    native.set_blend_mode(match paint.blend_mode() {
        BlendMode::SrcOver => sk::BlendMode::SrcOver,
        BlendMode::Modulate => sk::BlendMode::Modulate,
    });

    if let Some(shader) = paint.shader() {
        // A shader Skia refuses leaves the paint's solid color in place, as
        // when callers handed Skia the failed shader directly.
        native.set_shader(self::shader(shader));
    }

    native
}

fn shader(shader: &Shader) -> Option<sk::Shader> {
    match shader {
        Shader::LinearGradient(gradient) => {
            let stops = gradient.stops();
            let mut colors = [sk::Color4f::new(0.0, 0.0, 0.0, 0.0); MAX_GRADIENT_STOPS];
            let mut positions = [0.0; MAX_GRADIENT_STOPS];
            for (index, stop) in stops.iter().enumerate() {
                colors[index] = color4f(stop.color);
                positions[index] = stop.position;
            }

            let colors = sk::gradient::Colors::new(
                &colors[..stops.len()],
                (!gradient.is_evenly_spaced()).then_some(&positions[..stops.len()]),
                sk::TileMode::Clamp,
                None,
            );
            let gradient_definition =
                sk::gradient::Gradient::new(colors, sk::gradient::Interpolation::default());
            sk::gradient::shaders::linear_gradient(
                (point(gradient.start()), point(gradient.end())),
                &gradient_definition,
                None,
            )
        }
    }
}
