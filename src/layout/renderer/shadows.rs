//! Soft timer-label shadows in device pixels. Each immutable label owns one
//! colored mask. The caller supplies its baseline transform and paints the
//! foreground separately with ordinary native text rendering.

use crate::layout::renderer::RendererLabelData;
use image::{GrayImage, imageops};
use livesplit_core::rendering::FillShader;
use livesplit_gui::{
    diagnostics,
    graphics::{
        AlphaType, AutoCanvasRestore, Canvas, Color, Color4f, ColorType, IRect, Image, ImageInfo,
        Matrix, Paint, Point, Rect, Sampling, Surface, surfaces,
    },
};
use std::cell::{Cell, RefCell};

/// Displace the shadow far enough that its dark center clears the glyph edge.
pub const OFFSET: f32 = 0.075;
/// Gaussian standard deviation in em. A 30 px timer gets a 0.7 px soft edge.
const SIGMA: f32 = 0.023;
// Four standard deviations cover the Gaussian kernel. Round outward and
// leave one transparent texel for linear sampling at fractional offsets.
fn filter_border(sigma: f32) -> f32 {
    (4.0 * sigma).ceil().max(1.0) + 1.0
}

fn sigma(em_px: f32) -> f32 {
    // At large sizes a four-pixel soft edge already separates the shadow
    // from the glyph. Bound the filter work as the window grows further.
    (SIGMA * em_px).min(4.0)
}

/// Device pixels on each side of the translated glyphs that damage must cover.
pub fn halo(em_px: f32) -> f32 {
    filter_border(sigma(em_px))
}

/// Reuse the native raster context when successive timer values replace their
/// labels. A font's UI-thread labels paint serially and own their final images.
#[derive(Default)]
pub struct Scratch {
    surface: Cell<Option<Surface>>,
    reported_failure: Cell<bool>,
}

/// The last shadow for one immutable label, including its raster scale and phase.
#[derive(Default)]
pub struct Cache(RefCell<Option<(Key, Mask)>>);

#[cfg(test)]
impl Cache {
    pub fn image_id(&self) -> Option<u32> {
        match self.0.borrow().as_ref()? {
            (_, Mask::Ink(image, _)) => Some(image.unique_id()),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Mask {
    Empty,
    Ink(Image, Point),
    // Keep drawing text if a backend cannot allocate an offscreen surface.
    Direct,
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    // Includes the foreground's subpixel phase. Whole-pixel moves can keep
    // the same mask because the raster origin moves along with the label.
    transform: Matrix,
    size: (i32, i32),
    rgb: [u8; 3],
}

/// Paint the shadow of a baseline-positioned label under its axis-aligned transform.
pub fn paint(canvas: &Canvas, label: &RendererLabelData, [r, g, b, alpha]: [f32; 4]) {
    let matrix = canvas.local_to_device();
    let sigma = sigma(matrix.scale_x.abs().min(matrix.scale_y.abs()));
    if !sigma.is_normal() {
        return;
    }

    // The timer scene uses axis-aligned scale and translation.
    let offset = Point::new(matrix.scale_x * OFFSET, matrix.scale_y * OFFSET);
    let device = AutoCanvasRestore::guard(canvas, true);
    device.reset_matrix();
    // Key the mask by the viewport so a narrow damage clip can reuse it.
    // The usual two-pixel fringe covers hinting and native baseline snapping.
    let fringe = filter_border(sigma) + 2.0;
    let mut bounds = device
        .device_bounds()
        .with_offset(-offset)
        .with_outset((fringe, fringe));
    if let Some(ink) = label.damage_bounds {
        let Some(ink) =
            Rect::from_bounds(&[matrix.map_point(ink.tl()), matrix.map_point(ink.br())])
        else {
            return;
        };
        if !bounds.intersect(ink.with_outset((fringe, fringe))) {
            return;
        }
    }
    let pixels = bounds.round_out();
    if pixels.is_empty() {
        return;
    }

    let key = Key {
        transform: Matrix {
            translate_x: matrix.translate_x - pixels.left as f32,
            translate_y: matrix.translate_y - pixels.top as f32,
            ..matrix
        },
        size: (pixels.width(), pixels.height()),
        rgb: [r, g, b].map(|v| (v * 255.0).round() as u8),
    };

    let cached = label
        .shadow_image
        .0
        .borrow()
        .as_ref()
        .filter(|(previous, _)| *previous == key)
        .map(|(_, mask)| mask.clone());
    let mask = match cached {
        Some(mask) => mask,
        None => {
            let mask = make_image(label, key, sigma).unwrap_or_else(|| {
                if !label.font.shadow_scratch.reported_failure.replace(true) {
                    diagnostics::report(format_args!(
                        "[rendering] Could not rasterize a {} × {} text shadow; using native text",
                        key.size.0, key.size.1
                    ));
                }
                Mask::Direct
            });
            *label.shadow_image.0.borrow_mut() = Some((key, mask.clone()));
            mask
        }
    };
    match mask {
        Mask::Empty => {}
        Mask::Ink(image, inset) => {
            let at = Point::new(pixels.left as f32, pixels.top as f32) + inset + offset;
            let dst = Rect::from_xywh(at.x, at.y, image.width() as f32, image.height() as f32);
            let mut paint = Paint::default();
            paint.set_alpha_f(alpha);
            device.draw_image_rect(&image, None, dst, Sampling::Linear, &paint);
        }
        Mask::Direct => {
            device.concat(&matrix);
            device.translate((OFFSET, OFFSET));
            let ink = [r, g, b, alpha];
            let paragraph = label.shadow.get(label, &FillShader::SolidColor(ink), || {
                let mut paint = Paint::default();
                paint
                    .set_anti_alias(true)
                    .set_color4f(Color4f::new(r, g, b, alpha));
                paint
            });
            paragraph.paint(&device, (0.0, -label.baseline));
        }
    }
}

fn make_image(label: &RendererLabelData, key: Key, sigma: f32) -> Option<Mask> {
    // Bound the retained scratch per font to 512 KiB. Larger labels can use
    // the visible viewport temporarily without pinning a full-window surface.
    const MAX_RETAINED_PIXELS: i64 = 512 * 1024 / 4;
    let scratch = &label.font.shadow_scratch.surface;
    let cached = scratch.take();
    let mut surface = match cached {
        Some(surface) if surface.width() >= key.size.0 && surface.height() >= key.size.1 => surface,
        previous => {
            // Alternating a wide value with a tall one should not discard the
            // reusable context on every digit change.
            let (mut width, mut height) = key.size;
            if let Some(old) = &previous {
                width = width.max(old.width());
                height = height.max(old.height());
            }
            if i64::from(width) * i64::from(height) > MAX_RETAINED_PIXELS {
                scratch.set(previous);
                let mut temporary = surfaces::raster_n32_premul(key.size)?;
                return rasterize(&mut temporary, label, key, sigma);
            }
            let Some(surface) = surfaces::raster_n32_premul((width, height)) else {
                scratch.set(previous);
                return None;
            };
            surface
        }
    };
    let result = rasterize(&mut surface, label, key, sigma);
    scratch.set(Some(surface));
    result
}

fn rasterize(
    surface: &mut Surface,
    label: &RendererLabelData,
    key: Key,
    sigma: f32,
) -> Option<Mask> {
    let canvas = AutoCanvasRestore::guard(surface.canvas(), true);
    canvas.clip_rect(Rect::from_wh(key.size.0 as f32, key.size.1 as f32), false);
    canvas.clear(Color::TRANSPARENT);
    canvas.concat(&key.transform);
    // Render the same positioned native runs as the foreground, including
    // fallback and ellipses. Alpha alone also gives color glyphs one shadow.
    let glyphs = label
        .shadow
        .get(label, &FillShader::SolidColor([1.0; 4]), || {
            let mut paint = Paint::default();
            paint.set_anti_alias(true).set_color(Color::WHITE);
            paint
        });
    glyphs.paint(&canvas, (0.0, -label.baseline));
    drop(canvas);
    let pixels = surface.peek_pixels()?;
    let bytes = pixels.bytes()?;
    let stride = pixels.row_bytes();
    let (width, height) = key.size;
    let rows = bytes.chunks(stride);
    let mut ink = IRect::default();
    for (y, row) in rows.take(height as usize).enumerate() {
        let row = row[..width as usize * 4].as_chunks::<4>().0;
        if let Some(first) = row.iter().position(|p| p[3] != 0) {
            let last = row.iter().rposition(|p| p[3] != 0).unwrap_or(first);
            ink = ink.union(IRect::new(
                first as i32,
                y as i32,
                last as i32 + 1,
                y as i32 + 1,
            ));
        }
    }
    if ink.is_empty() {
        return Some(Mask::Empty);
    }

    // Color fonts and trimmed runs may need the viewport as a conservative
    // raster target. Blur and retain only their actual ink and transparent
    // filter border. This also keeps persistent whitespace labels cheap.
    let border = filter_border(sigma);
    let crop = Rect::from_irect(ink)
        .with_outset((border, border))
        .round_out()
        .intersection(IRect::new(0, 0, width, height))?;
    let (w, h) = (crop.width() as usize, crop.height() as usize);
    let mut coverage = Vec::with_capacity(w * h);
    for row in bytes.chunks(stride).skip(crop.top as usize).take(h) {
        let start = crop.left as usize * 4;
        coverage.extend(
            row[start..start + w * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3]),
        );
    }
    let mask = GrayImage::from_raw(w as u32, h as u32, coverage)?;
    let blurred = imageops::blur(&mask, sigma);
    let colors: [[u8; 4]; 256] = std::array::from_fn(|a| {
        let [r, g, b] = key.rgb.map(|v| ((usize::from(v) * a + 127) / 255) as u8);
        [r, g, b, a as u8]
    });
    let rgba: Vec<[u8; 4]> = blurred
        .as_raw()
        .iter()
        .map(|&a| colors[usize::from(a)])
        .collect();
    let info = ImageInfo::new(
        (crop.width(), crop.height()),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );
    let image = Image::from_pixels(&info, rgba.as_flattened(), w * 4)?;
    Some(Mask::Ink(
        image,
        Point::new(crop.left as f32, crop.top as f32),
    ))
}
