//! A bounded rendering of one layout background for an editor. The caller
//! owns positioning and the backdrop. The source and its last blur belong to
//! this sample, so changes to brightness or opacity reuse the filtered image.

use crate::layout::renderer::{
    RendererImage,
    scene::{blur_background, paint_background_image},
};
use livesplit_gui::graphics::{Canvas, Image, Rect};

pub struct BackgroundSample {
    source: RendererImage,
    blur: Option<(f32, Image)>,
}

impl BackgroundSample {
    /// Decode once per image for the editor and its row. Two pixels per logical point on
    /// the chooser's longest edge keep high-DPI previews sharp at a bounded cost.
    pub fn decode(bytes: &[u8], max_edge: u32) -> Option<Self> {
        Some(Self {
            source: RendererImage::decode(bytes, Some(max_edge))?,
            blur: None,
        })
    }

    /// Preserve the full image's aspect ratio, even if a particular timer
    /// window would crop the background to fit its components.
    pub fn fit(&self, bounds: Rect) -> Rect {
        let width = bounds
            .width()
            .min(bounds.height() * self.source.aspect_ratio);
        let height = width / self.source.aspect_ratio;
        Rect::from_xywh(
            bounds.center_x() - width * 0.5,
            bounds.center_y() - height * 0.5,
            width,
            height,
        )
    }

    pub fn draw(&mut self, canvas: &Canvas, rect: Rect, [brightness, opacity, blur]: [f32; 3]) {
        if opacity == 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let image = if blur == 0.0 {
            &self.source.image
        } else {
            if self.blur.as_ref().is_none_or(|(last, _)| *last != blur) {
                let filtered = blur_background(&self.source, blur)
                    .unwrap_or_else(|| self.source.image.clone());
                self.blur = Some((blur, filtered));
            }
            &self
                .blur
                .as_ref()
                .expect("the current blur was just cached")
                .1
        };

        // Brightness multiplies the destination in the layout renderer. Give
        // it a transparent layer so it cannot also darken the checkerboard.
        if brightness == 1.0 {
            canvas.save();
        } else {
            canvas.save_layer_alpha(rect, u8::MAX);
        }
        canvas.translate((rect.left, rect.top));
        canvas.scale((rect.width(), rect.height()));
        paint_background_image(canvas, image, brightness, opacity);
        canvas.restore();
    }
}
