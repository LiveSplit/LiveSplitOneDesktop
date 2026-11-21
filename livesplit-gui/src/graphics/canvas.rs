//! The drawing canvas and a guard that restores its saved state.
//!
//! The canvas itself is a backend resource; the guard is backend-independent
//! because it only uses the canvas's save stack.

use std::ops::Deref;

pub use crate::graphics::backend::Canvas;

/// A full-window target with the age of its pixels. Ordinary windows take a
/// cleared canvas. A renderer that owns every pixel can restore the regions
/// changed since this particular buffer was last presented.
pub struct WindowFrame<'a> {
    canvas: &'a Canvas,
    age: u8,
}

impl<'a> WindowFrame<'a> {
    /// Zero means the pixels are unknown. One means the preceding frame,
    /// two means the frame before it, and so on.
    pub fn new(canvas: &'a Canvas, age: u8) -> Self {
        Self { canvas, age }
    }

    /// Initialize the whole target for a conventional full-window repaint.
    pub fn cleared(self) -> &'a Canvas {
        self.canvas.clear(crate::graphics::Color::TRANSPARENT);
        self.canvas
    }

    /// Replace stale pixels, including alpha, before blending over them.
    /// Windows layered presentation may give transparent pixels hit-test alpha.
    pub fn into_parts(self) -> (&'a Canvas, u8) {
        (self.canvas, self.age)
    }
}

/// Constructs [`AutoRestoredCanvas`] guards.
pub struct AutoCanvasRestore;

impl AutoCanvasRestore {
    /// Remember the canvas's save depth (and push a save when `do_save`), so
    /// the returned guard restores the transform and clip when dropped, even
    /// on early returns.
    pub fn guard(canvas: &Canvas, do_save: bool) -> AutoRestoredCanvas<'_> {
        let save_count = canvas.save_count();
        if do_save {
            canvas.save();
        }

        AutoRestoredCanvas { canvas, save_count }
    }
}

/// Restores its canvas to the save depth it was created at when dropped.
/// Dereferences to the canvas for drawing in between.
pub struct AutoRestoredCanvas<'a> {
    canvas: &'a Canvas,
    save_count: usize,
}

impl Deref for AutoRestoredCanvas<'_> {
    type Target = Canvas;

    fn deref(&self) -> &Canvas {
        self.canvas
    }
}

impl Drop for AutoRestoredCanvas<'_> {
    fn drop(&mut self) {
        self.canvas.restore_to_count(self.save_count);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::graphics::{
        AlphaType, AutoCanvasRestore, Canvas, Color, ColorType, IRect, Image, ImageInfo, Paint,
        Rect, Sampling, surfaces,
    };

    /// Small enough for readback, with both a transparent strip and ink.
    pub(crate) const LAYER_SIZE: (i32, i32) = (12, 10);

    #[track_caller]
    pub(crate) fn verify_cached_region(canvas: &Canvas) {
        let layer = crate::graphics::CachedLayer::record(canvas, LAYER_SIZE, |offscreen| {
            let mut paint = Paint::default();
            paint.set_color(Color::GREEN);
            offscreen.draw_rect(Rect::from_xywh(2.0, 2.0, 6.0, 6.0), &paint);
        })
        .expect("the native canvas must support a compatible layer");
        canvas.clear(Color::RED);
        // Restoration is in physical pixels even after the window applies DPI.
        let guard = AutoCanvasRestore::guard(canvas, true);
        guard.scale((1.5, 1.5));
        assert!(layer.restore_rect(&guard, IRect::new(4, 3, 10, 7)));
        let info = ImageInfo::new(LAYER_SIZE, ColorType::RGBA8888, AlphaType::Premul);
        let mut pixels = vec![0; info.compute_min_byte_size()];
        assert!(canvas.read_pixels(&info, &mut pixels, info.min_row_bytes(), (0, 0)));
        for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % LAYER_SIZE.0 as usize, i / LAYER_SIZE.0 as usize);
            let expected = if !(3..7).contains(&y) || !(4..10).contains(&x) {
                [255, 0, 0, 255]
            } else if (2..8).contains(&x) {
                [0, 255, 0, 255]
            } else {
                [0; 4]
            };
            assert_eq!(*pixel, expected, "pixel ({x}, {y})");
        }
    }

    #[test]
    fn cached_raster_pixels_replace_alpha_only_inside_the_rectangle() {
        verify_cached_region(surfaces::raster_n32_premul(LAYER_SIZE).unwrap().canvas());
    }

    /// Side of the square [`stripes`] image, in pixels.
    const STRIPES_SIZE: i32 = 256;
    /// Side of the square [`drawn_gray`] surface, an eighth of the stripes.
    pub(crate) const REDUCED_SIZE: i32 = STRIPES_SIZE / 8;
    /// One white column in every this many.
    const STRIPE_PERIOD: i32 = 4;
    /// The gray that averaging the stripes gives: a quarter of white.
    pub(crate) const AVERAGED_GRAY: f32 = 255.0 / STRIPE_PERIOD as f32;
    /// How far a filtered reduction may stray from the exact average. Sampling
    /// without averaging lands on black, white or the 50% gray between two
    /// neighbouring columns, all far outside this.
    pub(crate) const AVERAGE_TOLERANCE: f32 = 16.0;

    /// Opaque vertical stripes, one white column in every [`STRIPE_PERIOD`]
    /// on black, whose detail only survives a strong reduction when it is
    /// averaged.
    #[track_caller]
    pub(crate) fn stripes() -> Image {
        let mut pixels = Vec::with_capacity((STRIPES_SIZE * STRIPES_SIZE * 4) as usize);

        for _ in 0..STRIPES_SIZE {
            for x in 0..STRIPES_SIZE {
                let value = if x % STRIPE_PERIOD == 0 { 255 } else { 0 };
                pixels.extend_from_slice(&[value, value, value, 255]);
            }
        }

        let info = ImageInfo::new(
            (STRIPES_SIZE, STRIPES_SIZE),
            ColorType::RGBA8888,
            AlphaType::Premul,
        );
        Image::from_pixels(&info, &pixels, STRIPES_SIZE as usize * 4)
            .expect("the stripes fixture is a valid image")
    }

    /// The mean gray across the middle row of a black [`REDUCED_SIZE`]
    /// square surface after `draw` paints into it, given the surface's
    /// bounds. The outermost columns are left out: filters that reach past
    /// the image's edge clamp to its first and last columns there.
    #[track_caller]
    pub(crate) fn drawn_gray(draw: impl FnOnce(&Canvas, Rect)) -> f32 {
        const EDGE_COLUMNS: usize = 2;
        let size = REDUCED_SIZE as usize;
        let mut surface = surfaces::raster_n32_premul((REDUCED_SIZE, REDUCED_SIZE))
            .expect("the small CPU surface allocates");
        surface.canvas().clear(Color::BLACK);
        draw(
            surface.canvas(),
            Rect::from_wh(REDUCED_SIZE as f32, REDUCED_SIZE as f32),
        );

        let mut pixels = vec![0; size * size * 4];
        assert!(surface.canvas().read_pixels(
            &ImageInfo::new(
                (REDUCED_SIZE, REDUCED_SIZE),
                ColorType::RGBA8888,
                AlphaType::Premul
            ),
            &mut pixels,
            size * 4,
            (0, 0),
        ));

        let row = &pixels[size / 2 * size * 4..][..size * 4];
        let columns = EDGE_COLUMNS..size - EDGE_COLUMNS;
        let count = columns.len() as f32;
        columns.map(|x| f32::from(row[x * 4])).sum::<f32>() / count
    }

    #[test]
    fn mipmap_sampling_averages_reductions_with_or_without_precomputed_levels() {
        // Images shown in the UI are drawn with mipmap sampling and need not
        // be prepared for it: both backends must average an eighth-size
        // reduction either way, or icons look coarse wherever someone forgot
        // to precompute their levels.
        let plain = stripes();
        let precomputed = plain.clone().with_default_mipmaps();

        for (name, image) in [("plain", plain), ("precomputed", precomputed)] {
            let gray = drawn_gray(|canvas, bounds| {
                canvas.draw_image_rect(
                    &image,
                    None,
                    bounds,
                    Sampling::LinearMipmapLinear,
                    &Paint::default(),
                );
            });

            assert!(
                (gray - AVERAGED_GRAY).abs() <= AVERAGE_TOLERANCE,
                "the {name} image reduced to gray {gray}, not about {AVERAGED_GRAY}"
            );
        }
    }

    #[test]
    fn mipmap_sampling_enlarges_with_bilinear_filtering() {
        // Two pixels, black then white, enlarged sixteen times: bilinear
        // filtering ramps linearly between their centres, as Skia does when
        // it enlarges with mipmap sampling. A sharper filter (Direct2D's
        // high-quality cubic) would ramp steeper and overshoot.
        const SOURCE_WIDTH: i32 = 2;
        const SCALE: f32 = 16.0;
        const WIDTH: i32 = SOURCE_WIDTH * SCALE as i32;
        // 8-bit rounding and the backends' filter arithmetic.
        const RAMP_TOLERANCE: f32 = 3.0;

        let info = ImageInfo::new((SOURCE_WIDTH, 1), ColorType::RGBA8888, AlphaType::Premul);
        let image = Image::from_pixels(&info, &[0, 0, 0, 255, 255, 255, 255, 255], 8)
            .expect("the two-pixel image is valid");
        let mut surface = surfaces::raster_n32_premul((WIDTH, 1)).unwrap();
        surface.canvas().clear(Color::BLACK);
        surface.canvas().draw_image_rect(
            &image,
            None,
            Rect::from_wh(WIDTH as f32, 1.0),
            Sampling::LinearMipmapLinear,
            &Paint::default(),
        );

        let mut pixels = vec![0; WIDTH as usize * 4];
        assert!(surface.canvas().read_pixels(
            &ImageInfo::new((WIDTH, 1), ColorType::RGBA8888, AlphaType::Premul),
            &mut pixels,
            WIDTH as usize * 4,
            (0, 0),
        ));

        for x in 0..WIDTH as usize {
            // The source position of this pixel's centre, from the first
            // source pixel's centre (0) to the second's (1).
            let position = ((x as f32 + 0.5) / SCALE - 0.5).clamp(0.0, 1.0);
            let expected = 255.0 * position;
            let actual = f32::from(pixels[x * 4]);
            assert!(
                (actual - expected).abs() <= RAMP_TOLERANCE,
                "column {x}: {actual}, not about {expected}"
            );
        }
    }

    #[test]
    fn guards_restore_the_clip_and_transform_they_found() {
        let mut surface = surfaces::raster_n32_premul((8, 8)).unwrap();
        let canvas = surface.canvas();
        let before = canvas.save_count();
        let bounds = canvas.local_clip_bounds();
        {
            let guard = AutoCanvasRestore::guard(canvas, true);
            guard.clip_rect(Rect::from_wh(2.0, 2.0), false);
            guard.translate((1.0, 1.0));
            assert_eq!(guard.save_count(), before + 1);
        }
        assert_eq!(canvas.save_count(), before);
        assert_eq!(canvas.local_clip_bounds(), bounds);
    }
}
