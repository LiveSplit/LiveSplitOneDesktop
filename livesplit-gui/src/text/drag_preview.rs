//! Hit tests and paints the selected glyph boxes from the existing paragraph
//! layout. Only starting a drag allocates a raster; its size is bounded even
//! when the selection spans the entire document.

use crate::{
    TextDragImage,
    graphics::{
        AlphaType, Color, ColorType, ImageInfo, Point, Rect, Surface, surfaces,
        text::{RectHeightStyle, RectWidthStyle},
    },
    text::{boundaries::utf8_range_to_utf16, paragraph::Paragraph},
};
use dpi::{PhysicalPosition, PhysicalSize};
use std::ops::Range;

pub(crate) struct SelectedText<'a> {
    pub paragraph: &'a Paragraph,
    pub text: &'a str,
    pub range: Range<usize>,
    pub origin: Point,
    pub clip: Rect,
}

impl SelectedText<'_> {
    fn boxes(&self) -> impl Iterator<Item = Rect> + '_ {
        self.paragraph
            .get_rects_for_range(
                utf8_range_to_utf16(self.text, self.range.clone()),
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            )
            .into_iter()
            .filter_map(|b| {
                let mut rect = b.rect.with_offset(self.origin);
                rect.intersect(self.clip).then_some(rect)
            })
    }

    pub fn contains(&self, point: Point) -> bool {
        !self.range.is_empty()
            && self.clip.contains(point)
            && self.boxes().any(|r| r.contains(point))
    }
}

// Crop very large selections around the original press. The pixel budget
// also bounds readback and the bitmap passed to the OS on high-DPI screens.
const MAX_WIDTH_PX: i32 = 480;
const MAX_HEIGHT_PX: i32 = 240;

pub(crate) struct Preview {
    surface: Surface,
    area: Rect,
    bounds: Rect,
    scale: f32,
}

impl Preview {
    pub fn new(press: Point, scale: f64) -> Option<Self> {
        let scale = scale as f32;
        let width = MAX_WIDTH_PX as f32 / scale;
        let height = MAX_HEIGHT_PX as f32 / scale;
        let area = Rect::from_xywh(press.x - width / 2.0, press.y - height / 2.0, width, height);
        let mut surface = surfaces::raster_n32_premul((MAX_WIDTH_PX, MAX_HEIGHT_PX))?;
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        canvas.scale((scale, scale));
        canvas.translate((-area.left, -area.top));
        Some(Self {
            surface,
            area,
            bounds: Rect::new_empty(),
            scale,
        })
    }

    pub fn draw(&mut self, selected: &SelectedText<'_>) {
        if selected.range.is_empty() || !selected.clip.intersects(self.area) {
            return;
        }
        let canvas = self.surface.canvas();
        // The boxes clip the paragraph to the selected text. Keep the space
        // between glyphs transparent so the drop target shows through.
        for mut rect in selected.boxes() {
            if rect.intersect(self.area) {
                self.bounds.join(rect);
                let save = canvas.save();
                canvas.clip_rect(rect, false);
                selected.paragraph.paint(canvas, selected.origin);
                canvas.restore_to_count(save);
            }
        }
    }

    pub fn finish(mut self) -> Option<TextDragImage> {
        if self.bounds.is_empty() {
            return None;
        }
        let left = ((self.bounds.left - self.area.left) * self.scale)
            .floor()
            .max(0.0) as i32;
        let top = ((self.bounds.top - self.area.top) * self.scale)
            .floor()
            .max(0.0) as i32;
        let right =
            (((self.bounds.right - self.area.left) * self.scale).ceil() as i32).min(MAX_WIDTH_PX);
        let bottom =
            (((self.bounds.bottom - self.area.top) * self.scale).ceil() as i32).min(MAX_HEIGHT_PX);
        let (w, h) = (right - left, bottom - top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let info = ImageInfo::new((w, h), ColorType::BGRA8888, AlphaType::Unpremul);
        let stride = info.min_row_bytes();
        let mut pixels = vec![0; stride * h as usize];
        if !self
            .surface
            .canvas()
            .read_pixels(&info, &mut pixels, stride, (left, top))
        {
            return None;
        }
        // Match Blink's desktop text drag opacity (kDragImageAlpha). Scale
        // only coverage because the Shell expects straight-alpha colors.
        // Adding half the divisor rounds to the nearest alpha, with ties up.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = ((u16::from(pixel[3]) * 3 + 2) / 4) as u8;
        }
        TextDragImage::new(
            PhysicalSize::new(w, h),
            PhysicalPosition::new(
                (MAX_WIDTH_PX / 2 - left).clamp(0, w - 1),
                (MAX_HEIGHT_PX / 2 - top).clamp(0, h - 1),
            ),
            pixels,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, Point, Preview, Rect};

    #[test]
    fn exported_pixels_scale_glyph_coverage_to_three_quarters() {
        // Use known coverage instead of relying on a particular font's
        // antialiasing to produce opaque, partially covered and empty pixels.
        for (coverage, expected_alpha) in [(0, 0), (1, 1), (2, 2), (3, 2), (128, 96), (255, 191)] {
            let mut preview = Preview::new(Point::new(0.0, 0.0), 1.0).unwrap();
            preview.bounds = Rect::from_xywh(0.0, 0.0, 1.0, 1.0);
            preview
                .surface
                .canvas()
                .clear(Color::from_argb(coverage, 255, 255, 255));
            let image = preview.finish().unwrap();
            assert_eq!(image.pixels()[3], expected_alpha, "coverage {coverage}");
        }
    }
}
