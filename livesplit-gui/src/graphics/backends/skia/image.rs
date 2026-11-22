//! Skia images behind [`crate::graphics::Image`].

use crate::graphics::{AlphaType, ColorType, ImageInfo};
use skia_safe as sk;

/// An immutable bitmap. Cloning shares the pixels.
#[derive(Clone)]
pub struct Image(sk::Image);

impl Image {
    pub(crate) fn from_native(image: sk::Image) -> Self {
        Self(image)
    }

    pub(crate) fn native(&self) -> &sk::Image {
        &self.0
    }

    /// Decode PNG, JPEG, GIF, BMP, ICO or WebP bytes. Decoding is deferred to
    /// the first draw; `None` when the header is not a supported format.
    pub fn from_encoded(bytes: &[u8]) -> Option<Self> {
        sk::Image::from_encoded(sk::Data::new_copy(bytes)).map(Self)
    }

    /// Copy decoded pixels described by `info`, with `row_bytes` per row.
    /// `None` when the pixels are too short or the description is invalid.
    pub fn from_pixels(info: &ImageInfo, pixels: &[u8], row_bytes: usize) -> Option<Self> {
        sk::images::raster_from_data(&native_info(info), sk::Data::new_copy(pixels), row_bytes)
            .map(Self)
    }

    /// The same image with a precomputed pyramid of filtered reductions for
    /// mipmap sampling. Skia builds the levels on demand for such draws
    /// anyway, but keeps those in a purgeable cache; these stay with the
    /// image, so an image drawn every frame never rebuilds them. When the
    /// levels cannot be built, the image is returned unchanged.
    #[must_use]
    pub fn with_default_mipmaps(self) -> Self {
        match self.0.with_default_mipmaps() {
            Some(image) => Self(image),
            None => self,
        }
    }

    /// An identifier unique to this image's pixels among all live images, so
    /// caches can tell a replaced image from a shared one.
    pub fn unique_id(&self) -> u32 {
        self.0.unique_id()
    }

    pub fn width(&self) -> i32 {
        self.0.width()
    }

    pub fn height(&self) -> i32 {
        self.0.height()
    }

    /// The image as PNG bytes, or `None` when encoding fails.
    pub fn encode_png(&self) -> Option<Vec<u8>> {
        self.0
            .encode(None, sk::EncodedImageFormat::PNG, None)
            .map(|data| data.as_bytes().to_vec())
    }
}

pub(crate) fn native_info(info: &ImageInfo) -> sk::ImageInfo {
    sk::ImageInfo::new(
        info.dimensions(),
        match info.color_type() {
            ColorType::RGBA8888 => sk::ColorType::RGBA8888,
            ColorType::BGRA8888 => sk::ColorType::BGRA8888,
        },
        match info.alpha_type() {
            AlphaType::Opaque => sk::AlphaType::Opaque,
            AlphaType::Premul => sk::AlphaType::Premul,
            AlphaType::Unpremul => sk::AlphaType::Unpremul,
        },
        None,
    )
}
