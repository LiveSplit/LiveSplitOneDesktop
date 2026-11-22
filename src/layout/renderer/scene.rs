//! Painting of core scene backgrounds, layers and their existing blur cache.
//!
//! Owns shader conversion, transforms, image sampling and background blur lookup;
//! labels supplies paragraphs and metrics, resources supplies decoded images/fonts.
//! The renderer calls background, bottom layer and top layer, in that order.
//! Callers provide the canvas and renderer-owned cache; this module neither presents
//! surfaces nor schedules frames.

use crate::layout::renderer::{
    RendererImage, RendererLabel, RendererLabelData, RendererPath, TimerEntity,
    labels::label_bounds,
};
use image::{ImageBuffer, imageops::FilterType};
use livesplit_core::{
    rendering::{Background, Entity, FillShader, Handle, Scene, Transform},
    settings::{BLUR_FACTOR, BackgroundImage},
};
use livesplit_gui::graphics::{
    AlphaType, BlendMode, Canvas, Color4f, ColorType, Image as RasterImage, ImageInfo, Matrix,
    Paint, PaintStyle, Path, Point, Rect, Sampling, Shader,
};
use std::hash::{DefaultHasher, Hash, Hasher};

pub const SHADOW_OFFSET: f32 = 0.05;

pub fn render_background(
    canvas: &Canvas,
    scene: &Scene<RendererPath, RendererImage, RendererLabel>,
    blurred_background_image: &mut Option<(u64, RasterImage)>,
) {
    match scene.background() {
        Some(Background::Shader(shader)) => {
            let bounds = canvas
                .local_clip_bounds()
                .unwrap_or_else(|| Rect::from_xywh(0.0, 0.0, 1.0, 1.0));

            let paint = paint_for_shader(
                shader,
                ([bounds.top, bounds.bottom], [bounds.left, bounds.right]),
            );

            canvas.draw_paint(&paint);
        }
        Some(Background::Image(background, transform)) => {
            let source_image = &*background.image;
            let image = if background.blur != 0.0 {
                blurred_background_image_for(background, blurred_background_image)
                    .unwrap_or_else(|| source_image.image.clone())
            } else {
                source_image.image.clone()
            };

            with_transform(canvas, transform, |canvas| {
                paint_background_image(canvas, &image, background.brightness, background.opacity);
            });
        }
        None => {}
    }
}

/// Paint into a unit square on a transparent destination. Brightness modulates
/// its pixels, so a caller with an existing backdrop must isolate the image.
pub fn paint_background_image(canvas: &Canvas, image: &RasterImage, brightness: f32, opacity: f32) {
    let mut paint = Paint::default();
    paint.set_alpha_f(opacity);
    draw_layout_image(canvas, image, &paint);

    if brightness != 1.0 {
        let mut modulate = Paint::default();

        modulate.set_color4f(Color4f::new(brightness, brightness, brightness, 1.0));

        modulate.set_blend_mode(BlendMode::Modulate);
        canvas.draw_rect(Rect::from_xywh(0.0, 0.0, 1.0, 1.0), &modulate);
    }
}

pub fn draw_layout_image(canvas: &Canvas, image: &RasterImage, paint: &Paint) {
    // Bilinear filtering alone aliases when shrinking icons substantially.
    // Interpolating between mip levels keeps minification smooth, including
    // fractional sizes from layout scaling / DPI, while retaining ordinary
    // bilinear sampling at the original size or when enlarging an image.
    canvas.draw_image_rect(
        image,
        None,
        Rect::from_xywh(0.0, 0.0, 1.0, 1.0),
        Sampling::LinearMipmapLinear,
        paint,
    );
}

pub fn render_layer<'a>(canvas: &Canvas, layer: impl IntoIterator<Item = &'a TimerEntity>) {
    for entity in layer {
        match entity {
            Entity::FillPath(path, shader, transform) => {
                if path.is_empty() {
                    continue;
                }

                let bounds = path_bounds(path);
                let paint = paint_for_shader(shader, bounds);
                with_transform(canvas, transform, |canvas| {
                    canvas.draw_path(path, &paint);
                });
            }
            Entity::StrokePath(path, stroke_width, color, transform) => {
                if path.is_empty() {
                    continue;
                }

                let mut paint = solid_paint(*color);
                paint.set_anti_alias(true);
                paint.set_style(PaintStyle::Stroke);
                paint.set_stroke_width(*stroke_width);
                with_transform(canvas, transform, |canvas| {
                    canvas.draw_path(path, &paint);
                });
            }
            Entity::Image(image, transform) => {
                let paint = Paint::default();
                with_transform(canvas, transform, |canvas| {
                    draw_layout_image(canvas, &image.image, &paint);
                });
            }
            Entity::Label(label, shader, text_shadow, transform) => {
                draw_label(canvas, &label.0, shader, *text_shadow, transform);
            }
        }
    }
}

/// Draw both passes at the core-provided baseline. Only the final ink is a
/// paragraph input; scaling and the shadow offset belong to the canvas.
pub fn draw_label(
    canvas: &Canvas,
    label: &RendererLabelData,
    shader: &FillShader,
    text_shadow: Option<[f32; 4]>,
    transform: &Transform,
) {
    if label.text.is_empty() {
        return;
    }

    // Core positions the label by its baseline. Both native paragraphs paint
    // from their layout origin, including when truncation inserts an ellipsis.
    let origin = (0.0, -label.baseline);

    if let Some(mut color) = text_shadow {
        color[3] *= shader_alpha(shader);
        let paragraph = label
            .shadow
            .get(label, &FillShader::SolidColor(color), || solid_paint(color));
        with_transform(
            canvas,
            &transform.pre_translate(SHADOW_OFFSET, SHADOW_OFFSET),
            |canvas| {
                paragraph.paint(canvas, origin);
            },
        );
    }

    let paragraph = label.foreground.get(label, shader, || {
        paint_for_shader(shader, label_bounds(label))
    });
    with_transform(canvas, transform, |canvas| paragraph.paint(canvas, origin));
}

fn with_transform(canvas: &Canvas, transform: &Transform, draw: impl FnOnce(&Canvas)) {
    canvas.save();
    canvas.concat(&Matrix::scale_translate(
        (transform.scale_x, transform.scale_y),
        (transform.x, transform.y),
    ));
    draw(canvas);
    canvas.restore();
}

fn solid_paint(color: [f32; 4]) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color4f(convert_color(color));
    paint
}

fn paint_for_shader(shader: &FillShader, (vertical, horizontal): ([f32; 2], [f32; 2])) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);

    match shader {
        FillShader::SolidColor(color) => {
            paint.set_color4f(convert_color(*color));
        }
        FillShader::VerticalGradient(top, bottom) => {
            if vertical[0].to_bits() == vertical[1].to_bits() {
                paint.set_color4f(convert_color(*top));
            } else {
                let colors = [convert_color(*top), convert_color(*bottom)];
                let shader = Shader::linear_gradient(
                    (Point::new(0.0, vertical[0]), Point::new(0.0, vertical[1])),
                    &colors,
                    None,
                );

                paint.set_shader(shader);
            }
        }
        FillShader::HorizontalGradient(left, right) => {
            if horizontal[0].to_bits() == horizontal[1].to_bits() {
                paint.set_color4f(convert_color(*left));
            } else {
                let colors = [convert_color(*left), convert_color(*right)];
                let shader = Shader::linear_gradient(
                    (
                        Point::new(horizontal[0], 0.0),
                        Point::new(horizontal[1], 0.0),
                    ),
                    &colors,
                    None,
                );

                paint.set_shader(shader);
            }
        }
    }

    paint
}

fn convert_color([r, g, b, a]: [f32; 4]) -> Color4f {
    Color4f::new(r, g, b, a)
}

fn shader_alpha(shader: &FillShader) -> f32 {
    match shader {
        FillShader::SolidColor([_, _, _, alpha]) => *alpha,
        FillShader::VerticalGradient([_, _, _, a1], [_, _, _, a2])
        | FillShader::HorizontalGradient([_, _, _, a1], [_, _, _, a2]) => 0.5 * (a1 + a2),
    }
}

fn path_bounds(path: &Path) -> ([f32; 2], [f32; 2]) {
    let bounds = path.bounds();
    ([bounds.top, bounds.bottom], [bounds.left, bounds.right])
}

fn blurred_background_image_for(
    image: &BackgroundImage<Handle<RendererImage>>,
    blurred_background_image: &mut Option<(u64, RasterImage)>,
) -> Option<RasterImage> {
    let key = hash_blurred_background(image);

    if blurred_background_image
        .as_ref()
        .is_none_or(|(cached_key, _)| *cached_key != key)
    {
        *blurred_background_image = Some((key, blur_background(&image.image, image.blur)?));
    }

    blurred_background_image
        .as_ref()
        .map(|(_, image)| image.clone())
}

pub fn blur_background(source: &RendererImage, blur: f32) -> Option<RasterImage> {
    let original = ImageBuffer::<image::Rgba<u8>, _>::from_raw(
        source.width,
        source.height,
        source.pixels.as_slice(),
    )?;

    let dim = source.width.max(source.height) as f32;
    let sigma = BLUR_FACTOR * blur * dim;
    const SIGMA_WHEN_SCALED: f32 = 2.0;
    let scale = SIGMA_WHEN_SCALED / sigma;

    let blurred = if scale < 1.0 {
        let resized = image::imageops::resize(
            &original,
            ((scale * original.width() as f32) as u32).max(1),
            ((scale * original.height() as f32) as u32).max(1),
            FilterType::Triangle,
        );

        image::imageops::blur(&resized, SIGMA_WHEN_SCALED)
    } else {
        image::imageops::blur(&original, sigma)
    };

    let info = ImageInfo::new(
        (blurred.width() as i32, blurred.height() as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );

    let blurred_image = RasterImage::from_pixels(&info, &blurred, blurred.width() as usize * 4)?;
    // Blur results replace the source image, so retain the same cached
    // minification support when the background is drawn smaller as well.
    Some(blurred_image.with_default_mipmaps())
}

fn hash_blurred_background(image: &BackgroundImage<Handle<RendererImage>>) -> u64 {
    let mut hasher = DefaultHasher::new();
    image.image.hash(&mut hasher);
    image.blur.to_bits().hash(&mut hasher);
    hasher.finish()
}
