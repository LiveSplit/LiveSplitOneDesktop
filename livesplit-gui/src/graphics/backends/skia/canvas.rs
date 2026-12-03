//! The Skia canvas behind [`crate::graphics::Canvas`].

use crate::graphics::{
    Color4f, Image, ImageInfo, Matrix, Paint, Path, Point, RRect, Rect, Sampling,
    backends::skia::{self, image::native_info},
};
use skia_safe as sk;

/// A drawing target with a transform and clip stack, borrowed for one frame.
///
/// Drawing calls take `&self`: the canvas is a native object with interior
/// state, borrowed (never owned) by the drawing code, and the transform and
/// clip are a stack that every caller restores with [`Canvas::save`] /
/// [`Canvas::restore_to_count`] before returning. Coordinates are logical
/// units mapped through the current transform.
#[repr(transparent)]
pub struct Canvas(sk::Canvas);

/// Borrow a Skia canvas as the GUI's canvas.
///
/// Only presenters that own Skia GPU surfaces need this; raster drawing goes
/// through [`crate::graphics::Surface`] and [`crate::graphics::draw_pixels`].
pub(crate) fn from_skia_canvas(canvas: &sk::Canvas) -> &Canvas {
    // SAFETY: `Canvas` is `repr(transparent)` over `sk::Canvas`, so both
    // references have the same layout, and the returned borrow keeps the
    // input's lifetime.
    unsafe { &*(canvas as *const sk::Canvas as *const Canvas) }
}

impl Canvas {
    pub(crate) fn native(&self) -> &sk::Canvas {
        &self.0
    }

    /// Whether the current drawing target sends its work to the GPU. This can
    /// change when a presenter switches to software after losing its device.
    pub fn is_gpu_backed(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.0.recording_context().is_some()
        }
        // The other Skia builds include only its CPU raster backend.
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    /// Replace every pixel inside the clip with `color`, ignoring blending.
    pub fn clear(&self, color: impl Into<Color4f>) {
        self.0.clear(skia::color4f(color.into()));
    }

    pub fn draw_rect(&self, rect: impl AsRef<Rect>, paint: &Paint) {
        self.0
            .draw_rect(skia::rect(rect.as_ref()), &skia::paint(paint));
    }

    /// A rectangle with the same elliptical radii at every corner.
    pub fn draw_round_rect(&self, rect: impl AsRef<Rect>, rx: f32, ry: f32, paint: &Paint) {
        self.0
            .draw_round_rect(skia::rect(rect.as_ref()), rx, ry, &skia::paint(paint));
    }

    pub fn draw_rrect(&self, rrect: impl AsRef<RRect>, paint: &Paint) {
        self.0
            .draw_rrect(skia::rrect(rrect.as_ref()), &skia::paint(paint));
    }

    /// The ellipse inscribed in `rect`.
    pub fn draw_oval(&self, rect: impl AsRef<Rect>, paint: &Paint) {
        self.0
            .draw_oval(skia::rect(rect.as_ref()), &skia::paint(paint));
    }

    pub fn draw_circle(&self, center: impl Into<Point>, radius: f32, paint: &Paint) {
        self.0
            .draw_circle(skia::point(center.into()), radius, &skia::paint(paint));
    }

    /// A line segment; the paint's fill style is ignored, lines are stroked.
    pub fn draw_line(&self, p1: impl Into<Point>, p2: impl Into<Point>, paint: &Paint) {
        self.0.draw_line(
            skia::point(p1.into()),
            skia::point(p2.into()),
            &skia::paint(paint),
        );
    }

    pub fn draw_path(&self, path: &Path, paint: &Paint) {
        self.0.draw_path(path.native(), &skia::paint(paint));
    }

    /// Fill the whole clip with the paint.
    pub fn draw_paint(&self, paint: &Paint) {
        self.0.draw_paint(&skia::paint(paint));
    }

    /// Draw `src` (the whole image without one) scaled into `dst`. Only the
    /// paint's alpha and blend mode apply.
    pub fn draw_image_rect(
        &self,
        image: &Image,
        src: Option<&Rect>,
        dst: impl AsRef<Rect>,
        sampling: Sampling,
        paint: &Paint,
    ) {
        let src = src.map(skia::rect);
        self.0.draw_image_rect_with_sampling_options(
            image.native(),
            src.as_ref()
                .map(|src| (src, sk::canvas::SrcRectConstraint::Strict)),
            skia::rect(dst.as_ref()),
            skia::sampling(sampling),
            &skia::paint(paint),
        );
    }

    /// Push the transform and clip; returns the depth before the push, for
    /// [`Canvas::restore_to_count`].
    pub fn save(&self) -> usize {
        self.0.save()
    }

    /// Push the transform and clip and draw into an offscreen layer that is
    /// composited with `alpha` (0–255) when restored. `bounds` limits the
    /// layer's size as a hint; drawing outside it may be dropped.
    pub fn save_layer_alpha(&self, bounds: impl Into<Option<Rect>>, alpha: u8) -> usize {
        let bounds = bounds.into().map(|bounds| skia::rect(&bounds));
        self.0.save_layer_alpha(bounds, alpha.into())
    }

    /// The number of saved states, including the initial one.
    pub fn save_count(&self) -> usize {
        self.0.save_count()
    }

    pub fn restore(&self) {
        self.0.restore();
    }

    /// Pop saved states until `count` remain.
    pub fn restore_to_count(&self, count: usize) {
        self.0.restore_to_count(count);
    }

    /// Intersect the clip with `rect` in local coordinates.
    pub fn clip_rect(&self, rect: impl AsRef<Rect>, anti_alias: bool) {
        self.0
            .clip_rect(skia::rect(rect.as_ref()), None, anti_alias);
    }

    /// Intersect the clip with a rounded rectangle in local coordinates.
    pub fn clip_rrect(&self, rrect: impl AsRef<RRect>, anti_alias: bool) {
        self.0
            .clip_rrect(skia::rrect(rrect.as_ref()), None, anti_alias);
    }

    pub fn translate(&self, delta: impl Into<Point>) {
        self.0.translate(skia::point(delta.into()));
    }

    pub fn scale(&self, (sx, sy): (f32, f32)) {
        self.0.scale((sx, sy));
    }

    /// Prepend `matrix` to the transform, so it applies to local coordinates first.
    pub fn concat(&self, matrix: &Matrix) {
        self.0.concat(&skia::matrix(matrix));
    }

    /// Full device-pixel extent of the target, independent of the current clip.
    pub fn device_bounds(&self) -> Rect {
        let size = self.0.base_layer_size();
        Rect::from_wh(size.width as f32, size.height as f32)
    }

    /// The current mapping from local units to device pixels.
    pub fn local_to_device(&self) -> Matrix {
        let m = self.0.local_to_device_as_3x3();
        Matrix {
            scale_x: m.scale_x(),
            skew_x: m.skew_x(),
            translate_x: m.translate_x(),
            scale_y: m.scale_y(),
            skew_y: m.skew_y(),
            translate_y: m.translate_y(),
        }
    }

    /// Return the transform to the identity.
    pub fn reset_matrix(&self) {
        self.0.reset_matrix();
    }

    /// The clip's bounds in local coordinates, or `None` when it is empty.
    pub fn local_clip_bounds(&self) -> Option<Rect> {
        self.0.local_clip_bounds().map(skia::from_rect)
    }

    /// How many device pixels one local unit spans at most under the current
    /// transform, or `None` when the transform has perspective or collapses
    /// an axis.
    pub fn device_scale(&self) -> Option<f32> {
        let scale = self.0.local_to_device_as_3x3().max_scale();
        (scale > 0.0).then_some(scale)
    }

    /// Copy pixels starting at `origin` into `pixels` in the format `info`
    /// describes. Returns false when the canvas has no readable pixels or the
    /// arguments do not fit.
    pub fn read_pixels(
        &self,
        info: &ImageInfo,
        pixels: &mut [u8],
        row_bytes: usize,
        origin: (i32, i32),
    ) -> bool {
        self.0
            .read_pixels(&native_info(info), pixels, row_bytes, origin)
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::{Color, surfaces};

    #[test]
    fn device_scale_follows_the_transform() {
        let mut surface = surfaces::raster_n32_premul((4, 4)).unwrap();
        let canvas = surface.canvas();
        assert_eq!(canvas.device_scale(), Some(1.0));
        canvas.scale((2.0, 3.0));
        assert_eq!(canvas.device_scale(), Some(3.0));
        canvas.clear(Color::WHITE);
    }
}
