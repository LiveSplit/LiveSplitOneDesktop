//! The GUI's 2D graphics API: geometry, colors, paints, paths, images, canvases,
//! raster surfaces and text layout.
//!
//! Every widget, popup, window and the application's timer renderer draw only
//! through this module, so the rasterizer underneath can differ per platform.
//! It owns the drawing vocabulary, not presentation: presenters create native
//! surfaces and lend the drawing code a [`Canvas`] for one frame.
//!
//! Two kinds of items live here:
//!
//! - Plain values ([`Point`], [`Rect`], [`RRect`], [`Matrix`], [`Color`],
//!   [`Color4f`], [`Paint`], [`Shader`] and the text enums in [`text`]) are
//!   defined once in this module. They hold no native resources; backends
//!   convert them when drawing.
//! - Resources (canvases, paths, images, surfaces, typefaces and paragraphs)
//!   wrap native objects, so the selected backend defines them and this module
//!   re-exports them. Every backend must provide the same items with the same
//!   inherent methods and semantics; callers compile against whichever backend
//!   the target selects, which makes that shared API the contract. The contract
//!   is documented on the backend items.
//!
//! The names and semantics deliberately follow Skia, which the GUI was first
//! written against: geometry, hit testing and text navigation depend on exact
//! edge cases (half-open containment, UTF-16 paragraph offsets, hairline
//! strokes), and keeping them lets a backend change preserve behavior.
//!
//! Windows draws with Direct2D and DirectWrite, which keeps Skia and its ICU
//! data out of the Windows executable; the `skia-windows` feature selects Skia
//! there instead, for comparison. Every other platform draws with Skia.
//!
//! Callers keep resources on the UI thread that created them; the backends make
//! no thread-safety promises beyond what their native objects provide.

pub(crate) mod backends;

pub(crate) mod buffers;
pub mod canvas;
pub(crate) mod color;
pub mod drawing;
mod geometry;
pub mod icons;
pub mod paint;
mod pixels;
pub mod text;

// The rest of the module names the selected backend as `backend`, so only
// these two lines differ between targets.
#[cfg(direct2d_backend)]
use backends::direct2d as backend;
#[cfg(skia_backend)]
use backends::skia as backend;

pub use backend::{CachedLayer, Image, Path, PathBuilder, Pixmap, Surface, surfaces};
pub use canvas::{AutoCanvasRestore, Canvas, WindowFrame};
pub use color::{Color, Color4f};
pub use geometry::{Containable, IRect, Matrix, Point, RRect, Rect, Size, Vector};
pub use paint::{BlendMode, GradientStop, LinearGradient, Paint, Sampling, Shader};
pub use pixels::{AlphaType, ColorType, ImageInfo};

/// The paint style enum under the name Skia exposes at its crate root.
pub use paint::Style as PaintStyle;

/// A rasterizer the graphics API can draw with.
///
/// Rasterizers round antialiased edges and gradients differently, so pixel
/// tests outside this crate compare against the selected one's images.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Skia, on every platform but Windows, and on Windows with the
    /// `skia-windows` feature.
    Skia,
    /// Direct2D and DirectWrite, on Windows by default.
    Direct2D,
}

/// The rasterizer this build draws with.
#[cfg(direct2d_backend)]
pub const BACKEND: Backend = Backend::Direct2D;
/// The rasterizer this build draws with.
#[cfg(skia_backend)]
pub const BACKEND: Backend = Backend::Skia;

#[cfg(direct2d_backend)]
pub(crate) use crate::graphics::backends::direct2d::{draw_opaque_pixels, factories};
#[cfg(all(target_os = "windows", skia_backend))]
// Skia's raster text is grayscale. Its premultiplied pixels can also go
// straight to an opaque GDI bitmap, which ignores their alpha byte.
pub(crate) use crate::graphics::backends::skia::{
    draw_pixels as draw_opaque_pixels, from_skia_canvas,
};
pub(crate) use backend::draw_pixels;

#[cfg(test)]
mod tests {
    use super::{BACKEND, Backend, Color, draw_pixels};

    #[test]
    fn windows_draws_with_direct2d_unless_skia_is_requested() {
        // The build script makes this choice from the target and the
        // features; the release executable's size depends on it.
        let expected = if cfg!(target_os = "windows") && !cfg!(feature = "skia-windows") {
            Backend::Direct2D
        } else {
            Backend::Skia
        };
        assert_eq!(BACKEND, expected);
    }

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
