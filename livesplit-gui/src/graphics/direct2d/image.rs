//! Device-independent images behind [`crate::graphics::Image`].
//!
//! Direct2D bitmaps belong to one device, but the shared API creates images
//! without a canvas. An image therefore keeps its pixels on the CPU
//! (premultiplied BGRA, the format every Direct2D target here accepts) and
//! uploads them to a bitmap the first time a device draws it, caching that
//! bitmap for the last device. Encoded images are decoded lazily on first use,
//! as Skia defers decoding to the first draw, using the `image` crate the
//! application already links.

use crate::graphics::{AlphaType, ColorType, ImageInfo, direct2d};
use image::{ImageFormat, ImageReader, codecs::png::PngEncoder};
use std::{
    io::Cursor,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
};
use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
            D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1, ID2D1Device,
            ID2D1DeviceContext,
        },
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    core::Interface,
};

/// Bytes per premultiplied BGRA pixel.
const BYTES_PER_PIXEL: usize = 4;

/// The source of image identifiers. Skia hands out process-unique IDs the same
/// way; caches compare them to tell a replaced image from a shared one, which
/// pointer identity cannot do once an image's memory is reused.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// An immutable bitmap. Cloning shares the pixels. Images may be decoded on
/// worker threads and shared across them, as Skia's can.
#[derive(Clone)]
pub struct Image(Arc<ImageData>);

struct ImageData {
    id: u32,
    width: i32,
    height: i32,
    /// Shared by the mipmapped copy, so it never copies pixels.
    pixels: Arc<Pixels>,
    mipmaps: bool,
    bitmap: Mutex<Option<CachedBitmap>>,
}

/// The bitmap last uploaded, and the device it belongs to.
struct CachedBitmap {
    device: ID2D1Device,
    bitmap: ID2D1Bitmap1,
}

// SAFETY: Both are resources of the process's multithreaded Direct2D factory,
// which serializes their use; the cache's mutex additionally keeps the entry
// itself consistent.
unsafe impl Send for CachedBitmap {}

struct Pixels {
    encoded: Option<(Box<[u8]>, ImageFormat)>,
    /// Tightly packed premultiplied BGRA rows, or `None` when decoding failed.
    decoded: OnceLock<Option<Box<[u8]>>>,
}

impl Image {
    fn new(width: i32, height: i32, pixels: Pixels, mipmaps: bool) -> Self {
        Self::share(width, height, Arc::new(pixels), mipmaps)
    }

    fn share(width: i32, height: i32, pixels: Arc<Pixels>, mipmaps: bool) -> Self {
        Self(Arc::new(ImageData {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            pixels,
            mipmaps,
            bitmap: Mutex::new(None),
        }))
    }

    /// Decode PNG, JPEG, GIF, BMP, ICO or WebP bytes. Decoding is deferred to
    /// the first draw; `None` when the header is not a supported format.
    pub fn from_encoded(bytes: &[u8]) -> Option<Self> {
        let format = image::guess_format(bytes).ok()?;
        let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .ok()?;
        let (width, height) = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
        let pixels = Pixels {
            encoded: Some((bytes.into(), format)),
            decoded: OnceLock::new(),
        };
        Some(Self::new(width, height, pixels, false))
    }

    /// Copy decoded pixels described by `info`, with `row_bytes` per row.
    /// `None` when the pixels are too short or the description is invalid.
    pub fn from_pixels(info: &ImageInfo, pixels: &[u8], row_bytes: usize) -> Option<Self> {
        let (width, height) = info.dimensions();
        let (columns, rows) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
        if columns == 0 || rows == 0 || row_bytes < columns * BYTES_PER_PIXEL {
            return None;
        }

        let needed = row_bytes.checked_mul(rows - 1)? + columns * BYTES_PER_PIXEL;
        if pixels.len() < needed {
            return None;
        }

        let mut converted = vec![0; columns * rows * BYTES_PER_PIXEL].into_boxed_slice();
        for (row, target) in converted
            .chunks_exact_mut(columns * BYTES_PER_PIXEL)
            .enumerate()
        {
            let source = &pixels[row * row_bytes..][..columns * BYTES_PER_PIXEL];
            for (source, target) in source
                .as_chunks::<BYTES_PER_PIXEL>()
                .0
                .iter()
                .zip(target.as_chunks_mut::<BYTES_PER_PIXEL>().0)
            {
                let [b, g, r, a] = match info.color_type() {
                    ColorType::BGRA8888 => *source,
                    ColorType::RGBA8888 => [source[2], source[1], source[0], source[3]],
                };
                *target = match info.alpha_type() {
                    // Opaque pixels' alpha is ignored, as in Skia.
                    AlphaType::Opaque => [b, g, r, u8::MAX],
                    AlphaType::Premul => [b, g, r, a],
                    AlphaType::Unpremul => premultiply([b, g, r, a]),
                };
            }
        }

        let pixels = Pixels {
            encoded: None,
            decoded: OnceLock::from(Some(converted)),
        };
        Some(Self::new(width, height, pixels, false))
    }

    /// The same image with a cached pyramid of filtered reductions, so
    /// mipmap sampling can average detail when it is drawn much smaller. When
    /// the levels cannot be built, the image is returned unchanged.
    ///
    /// Direct2D filters reductions itself when an image is drawn with mipmap
    /// sampling, so this shares the pixels and records that the caller asked
    /// for it. Like Skia's, the result is a new image with its own ID.
    #[must_use]
    pub fn with_default_mipmaps(self) -> Self {
        let data = &self.0;
        Self::share(data.width, data.height, data.pixels.clone(), true)
    }

    /// An identifier unique to this image's pixels among all live images, so
    /// caches can tell a replaced image from a shared one.
    pub fn unique_id(&self) -> u32 {
        self.0.id
    }

    pub fn width(&self) -> i32 {
        self.0.width
    }

    pub fn height(&self) -> i32 {
        self.0.height
    }

    /// The image as PNG bytes, or `None` when encoding fails.
    pub fn encode_png(&self) -> Option<Vec<u8>> {
        let pixels = self.pixels()?;
        let mut rgba = Vec::with_capacity(pixels.len());
        for &[b, g, r, a] in pixels.as_chunks::<BYTES_PER_PIXEL>().0 {
            rgba.extend_from_slice(&unpremultiply([r, g, b, a]));
        }

        let mut png = Vec::new();
        let encoded = image::ImageEncoder::write_image(
            PngEncoder::new(&mut png),
            &rgba,
            self.0.width as u32,
            self.0.height as u32,
            image::ExtendedColorType::Rgba8,
        );
        direct2d::reported(encoded, "encode an image as PNG")?;
        Some(png)
    }

    /// Whether the caller asked for mipmapped reductions.
    pub(crate) fn has_mipmaps(&self) -> bool {
        self.0.mipmaps
    }

    /// The premultiplied BGRA pixels, decoding them on first use.
    pub(crate) fn pixels(&self) -> Option<&[u8]> {
        let pixels = &self.0.pixels;
        pixels
            .decoded
            .get_or_init(|| {
                let (encoded, format) = pixels.encoded.as_ref()?;
                // The header was valid when the image was created, so a
                // failure here means corrupt data after it.
                let decoded = direct2d::reported(
                    image::load_from_memory_with_format(encoded, *format),
                    "decode an image",
                )?
                .into_rgba8();
                let mut pixels = decoded.into_raw();
                for pixel in pixels.as_chunks_mut::<BYTES_PER_PIXEL>().0 {
                    let [r, g, b, a] = *pixel;
                    *pixel = premultiply([b, g, r, a]);
                }
                Some(pixels.into_boxed_slice())
            })
            .as_deref()
    }

    /// This image as a bitmap of `context`'s device, uploading it when the
    /// cached bitmap belongs to another device. `None` when the pixels cannot
    /// be decoded or the device refuses the bitmap.
    pub(crate) fn bitmap(&self, context: &ID2D1DeviceContext) -> Option<ID2D1Bitmap1> {
        // SAFETY: The device context is live for the call.
        let device = direct2d::reported(unsafe { context.GetDevice() }, "read a context's device")?;
        let mut cache = self
            .0
            .bitmap
            .lock()
            .expect("no panic happens while the bitmap cache is locked");
        if let Some(cached) = &*cache
            && cached.device.as_raw() == device.as_raw()
        {
            return Some(cached.bitmap.clone());
        }

        let pixels = self.pixels()?;
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        // SAFETY: `pixels` holds `height` tightly packed rows of `width`
        // BGRA pixels and outlives the call, which copies them.
        let bitmap = unsafe {
            context.CreateBitmap(
                D2D_SIZE_U {
                    width: self.0.width as u32,
                    height: self.0.height as u32,
                },
                Some(pixels.as_ptr().cast()),
                self.0.width as u32 * BYTES_PER_PIXEL as u32,
                &properties,
            )
        };
        let bitmap = direct2d::reported(bitmap, "upload an image")?;

        *cache = Some(CachedBitmap {
            device,
            bitmap: bitmap.clone(),
        });
        Some(bitmap)
    }
}

/// Scale color channels by alpha, rounding like Skia's 8-bit premultiply.
fn premultiply([c0, c1, c2, a]: [u8; 4]) -> [u8; 4] {
    let scale = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    [scale(c0), scale(c1), scale(c2), a]
}

/// The inverse of [`premultiply`], for encoding.
pub(crate) fn unpremultiply([c0, c1, c2, a]: [u8; 4]) -> [u8; 4] {
    if a == 0 {
        return [0; 4];
    }

    let scale = |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
    [scale(c0), scale(c1), scale(c2), a]
}

#[cfg(test)]
mod tests {
    use super::{premultiply, unpremultiply};

    #[test]
    fn premultiplied_round_trips_keep_opaque_and_transparent_pixels() {
        assert_eq!(premultiply([10, 20, 30, 255]), [10, 20, 30, 255]);
        assert_eq!(premultiply([200, 100, 50, 0]), [0, 0, 0, 0]);
        assert_eq!(premultiply([255, 255, 255, 128]), [128, 128, 128, 128]);
        assert_eq!(unpremultiply([128, 128, 128, 128]), [255, 255, 255, 128]);
    }
}
