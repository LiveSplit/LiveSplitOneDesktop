//! Skia raster surfaces: owned test/offscreen surfaces and drawing straight
//! into a presenter's borrowed pixel buffer.

use crate::{
    error::GuiResult,
    graphics::{
        Canvas, Color, Image, ImageInfo,
        skia::{self, canvas::from_skia_canvas, image::native_info},
    },
};
use skia_safe as sk;
use std::io;

/// A CPU surface that owns its pixels, in the native 32-bit order with
/// premultiplied alpha.
pub struct Surface(sk::Surface);

pub mod surfaces {
    //! Constructors for raster [`Surface`]s.

    use super::Surface;
    use skia_safe as sk;

    /// A zero-initialized (transparent) surface of `width` × `height` pixels,
    /// or `None` for empty or oversized dimensions.
    pub fn raster_n32_premul((width, height): (i32, i32)) -> Option<Surface> {
        sk::surfaces::raster_n32_premul((width, height)).map(Surface)
    }
}

impl Surface {
    /// The surface's canvas. Its transform and clip persist between calls.
    pub fn canvas(&mut self) -> &Canvas {
        from_skia_canvas(self.0.canvas())
    }

    pub fn width(&self) -> i32 {
        self.0.width()
    }

    pub fn height(&self) -> i32 {
        self.0.height()
    }

    /// Direct read access to the pixels drawn so far.
    pub fn peek_pixels(&mut self) -> Option<Pixmap<'_>> {
        self.0.peek_pixels().map(Pixmap)
    }

    /// An immutable copy of the current contents.
    pub fn image_snapshot(&mut self) -> Image {
        Image::from_native(self.0.image_snapshot())
    }

    /// Copy pixels starting at `origin`, converted to `info`'s format.
    pub fn read_pixels(
        &mut self,
        info: &ImageInfo,
        pixels: &mut [u8],
        row_bytes: usize,
        origin: (i32, i32),
    ) -> bool {
        self.0
            .read_pixels(&native_info(info), pixels, row_bytes, origin)
    }
}

/// A borrowed view of a surface's pixels.
pub struct Pixmap<'a>(sk::Pixmap<'a>);

impl Pixmap<'_> {
    /// The raw rows, including any row padding, or `None` without storage.
    pub fn bytes(&self) -> Option<&[u8]> {
        self.0.bytes()
    }

    pub fn row_bytes(&self) -> usize {
        self.0.row_bytes()
    }

    pub fn width(&self) -> i32 {
        self.0.width()
    }

    pub fn height(&self) -> i32 {
        self.0.height()
    }

    /// The unpremultiplied color of one pixel.
    pub fn get_color(&self, (x, y): (i32, i32)) -> Color {
        skia::from_color(self.0.get_color((x, y)))
    }
}

/// Draw straight into a presenter's borrowed BGRA, premultiplied pixel buffer.
///
/// The presenter owns memory and presentation; this helper only borrows pixels.
/// Callers supply validated dimensions and exclusively borrow enough storage for
/// the complete surface, keeping it mapped until the drawing callback returns.
pub(crate) fn draw_pixels<T>(
    pixels: &mut [u32],
    size: (u32, u32),
    draw: impl FnOnce(&Canvas) -> GuiResult<T>,
) -> GuiResult<T> {
    // Render directly into the presenter's allocation. The borrowed surface
    // must be dropped before presentation or resize can reuse/unmap its memory.
    // BGRA matches Windows DIBs; portable softbuffer fixes up byte order and its
    // reserved byte afterwards. Windows opaque buffers need no pixel pass.
    let info = sk::ImageInfo::new(
        (size.0 as i32, size.1 as i32),
        sk::ColorType::BGRA8888,
        sk::AlphaType::Premul,
        None,
    );

    let result = {
        let mut surface = sk::surfaces::wrap_pixels(
            &info,
            bytemuck::cast_slice_mut(pixels),
            size.0 as usize * 4,
            None,
        )
        .ok_or_else(|| io::Error::other("failed to wrap presentation memory with Skia"))?;
        draw(from_skia_canvas(surface.canvas()))?
    };

    Ok(result)
}

#[cfg(test)]
mod tests {
    use crate::graphics::{Color, draw_pixels};

    #[test]
    fn raster_writes_bgra_directly_and_retains_premultiplied_alpha() {
        let mut pixels = [0; 4];

        for (color, expected) in [
            (Color::from_argb(255, 17, 34, 51), [51, 34, 17, 255]),
            (Color::from_argb(128, 255, 0, 0), [0, 0, 128, 128]),
            (Color::TRANSPARENT, [0, 0, 0, 0]),
        ] {
            draw_pixels(&mut pixels, (2, 2), |canvas| {
                canvas.clear(color);
                Ok(())
            })
            .unwrap();
            assert!(pixels.iter().all(|pixel| pixel.to_ne_bytes() == expected));
        }
    }
}
