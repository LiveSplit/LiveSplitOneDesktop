//! Descriptions of raw pixel memory: channel order, alpha interpretation and
//! dimensions.
//!
//! These are plain values used to read pixels back from surfaces and to create
//! images from decoded pixels. They own no memory.

/// The order and size of a pixel's channels in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorType {
    /// Bytes R, G, B, A.
    RGBA8888,
    /// Bytes B, G, R, A.
    BGRA8888,
}

impl ColorType {
    /// The native 32-bit order raster surfaces use. Every supported target is
    /// little-endian, where that is B, G, R, A in memory.
    pub const fn n32() -> Self {
        Self::BGRA8888
    }

    pub const fn bytes_per_pixel(self) -> usize {
        4
    }
}

/// How the alpha channel relates to the color channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlphaType {
    /// Every pixel is opaque; the alpha channel is ignored.
    Opaque,
    /// Color channels are already multiplied by alpha.
    Premul,
    /// Color channels are independent of alpha.
    Unpremul,
}

/// The dimensions and format of a block of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageInfo {
    width: i32,
    height: i32,
    color_type: ColorType,
    alpha_type: AlphaType,
}

impl ImageInfo {
    pub fn new((width, height): (i32, i32), color_type: ColorType, alpha_type: AlphaType) -> Self {
        Self {
            width,
            height,
            color_type,
            alpha_type,
        }
    }

    /// The native order with premultiplied alpha, as raster surfaces use.
    pub fn new_n32_premul(dimensions: (i32, i32)) -> Self {
        Self::new(dimensions, ColorType::n32(), AlphaType::Premul)
    }

    pub const fn width(&self) -> i32 {
        self.width
    }

    pub const fn height(&self) -> i32 {
        self.height
    }

    pub const fn dimensions(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub const fn color_type(&self) -> ColorType {
        self.color_type
    }

    pub const fn alpha_type(&self) -> AlphaType {
        self.alpha_type
    }

    pub const fn bytes_per_pixel(&self) -> usize {
        self.color_type.bytes_per_pixel()
    }

    /// The bytes in one tightly packed row.
    pub fn min_row_bytes(&self) -> usize {
        self.width.max(0) as usize * self.bytes_per_pixel()
    }

    /// The bytes in the whole tightly packed image.
    pub fn compute_min_byte_size(&self) -> usize {
        self.min_row_bytes() * self.height.max(0) as usize
    }
}
