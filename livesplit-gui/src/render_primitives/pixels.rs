//! Conversion from the raster backend's premultiplied BGRA storage to portable surface words.
//!
//! Owns byte order and the selected alpha/reserved-byte operation, not native
//! surface capability or display-protocol detection. The presenter selects the
//! policy and supplies its exclusively borrowed, freshly painted buffer before
//! notifying/presenting it. Opaque changes only alpha; it does not unpremultiply
//! RGB. On little-endian hosts, Preserve skips the pixel traversal.

#[derive(Clone, Copy, Debug)]
pub(crate) enum PixelAlpha {
    Unused,
    Opaque,
    Preserve,
}

impl PixelAlpha {
    /// Only an unchanged native layout can be used again as drawing input.
    pub(crate) fn preserves_pixels(self) -> bool {
        cfg!(target_endian = "little") && matches!(self, Self::Preserve)
    }
}

pub(crate) fn prepare_pixels(pixels: &mut [u32], alpha: PixelAlpha) {
    // Little-endian native alpha buffers already have exactly the format the backend
    // painted. Avoid a full-frame pass when neither alpha nor byte order changes.
    if alpha.preserves_pixels() {
        return;
    }

    for pixel in pixels {
        let bgra = u32::from_le(*pixel);
        *pixel = match alpha {
            PixelAlpha::Preserve => bgra,
            PixelAlpha::Opaque => bgra | 0xff00_0000,
            // XRGB surfaces reserve the high byte. In particular, preserve this
            // contract for depth-24 X11 windows and backends without alpha.
            PixelAlpha::Unused => bgra & 0x00ff_ffff,
        };
    }
}

#[cfg(test)]
mod tests {
    //! Existing hermetic conversion/raster checks, independent of native windows.
    //!
    //! These fixtures guard pixel bytes and premultiplied alpha on the test host;
    //! native surface selection, compositor behavior and other endian hosts remain
    //! separate verification responsibilities.

    use crate::{
        graphics::{Color, draw_pixels},
        render_primitives::pixels::*,
    };

    #[test]
    fn portable_pixels_preserve_channels_and_clear_reserved_byte() {
        let mut pixels = [u32::from_ne_bytes([0x33, 0x22, 0x11, 0xff])];
        prepare_pixels(&mut pixels, PixelAlpha::Unused);
        assert_eq!(pixels, [0x0011_2233]);
    }

    #[test]
    fn wayland_pixels_keep_popup_alpha_and_opaque_windows_visible() {
        // Exercise the shared rasterizer and the final presentation conversion
        // together. Moving rasterization into its own module must not drop the
        // alpha policy for timer backgrounds, popup corners, or opaque editors.
        let mut pixels = [0xdead_beef; 4];

        for (alpha, translucent, clear) in [
            (PixelAlpha::Preserve, 0x8080_0000, 0),
            (PixelAlpha::Opaque, 0xff80_0000, 0xff00_0000),
        ] {
            for (color, expected) in [
                (Color::from_argb(128, 255, 0, 0), translucent),
                (Color::TRANSPARENT, clear),
            ] {
                draw_pixels(&mut pixels, (2, 2), |canvas| {
                    canvas.clear(color);
                    Ok(())
                })
                .unwrap();
                prepare_pixels(&mut pixels, alpha);
                assert_eq!(pixels, [expected; 4]);
            }
        }
    }
}
