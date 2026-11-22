//! Backend-independent sRGB colors: packed 8-bit ARGB and floating-point RGBA.
//!
//! Both are unpremultiplied plain values; backends premultiply when they paint.
//! [`Color`] packs `0xAARRGGBB` exactly like the theme and settings code expect,
//! so constants written as hex keep their meaning.

pub(crate) mod editing;

/// An unpremultiplied 8-bit sRGB color packed as `0xAARRGGBB`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Color(u32);

impl Color {
    pub const TRANSPARENT: Self = Self(0x0000_0000);
    pub const BLACK: Self = Self(0xff00_0000);
    pub const DARK_GRAY: Self = Self(0xff44_4444);
    pub const GRAY: Self = Self(0xff88_8888);
    pub const LIGHT_GRAY: Self = Self(0xffcc_cccc);
    pub const WHITE: Self = Self(0xffff_ffff);
    pub const RED: Self = Self(0xffff_0000);
    pub const GREEN: Self = Self(0xff00_ff00);
    pub const BLUE: Self = Self(0xff00_00ff);
    pub const YELLOW: Self = Self(0xffff_ff00);
    pub const CYAN: Self = Self(0xff00_ffff);
    pub const MAGENTA: Self = Self(0xffff_00ff);

    pub const fn new(argb: u32) -> Self {
        Self(argb)
    }

    pub const fn from_argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Self(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
    }

    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self::from_argb(0xff, r, g, b)
    }

    pub const fn a(self) -> u8 {
        (self.0 >> 24) as u8
    }

    pub const fn r(self) -> u8 {
        (self.0 >> 16) as u8
    }

    pub const fn g(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub const fn b(self) -> u8 {
        self.0 as u8
    }

    /// The same RGB with a replaced alpha.
    #[must_use]
    pub const fn with_a(self, a: u8) -> Self {
        Self::from_argb(a, self.r(), self.g(), self.b())
    }
}

impl From<u32> for Color {
    fn from(argb: u32) -> Self {
        Self(argb)
    }
}

impl From<Color> for u32 {
    fn from(color: Color) -> Self {
        color.0
    }
}

/// An unpremultiplied sRGB color with floating-point channels in `0..=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color4f {
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Clamp each channel and truncate to 8 bits.
    pub fn to_color(self) -> Color {
        fn channel(value: f32) -> u8 {
            (value.clamp(0.0, 1.0) * 255.0) as u8
        }

        Color::from_argb(
            channel(self.a),
            channel(self.r),
            channel(self.g),
            channel(self.b),
        )
    }

    #[must_use]
    pub fn to_opaque(self) -> Self {
        Self { a: 1.0, ..self }
    }
}

impl From<Color> for Color4f {
    fn from(color: Color) -> Self {
        fn channel(value: u8) -> f32 {
            f32::from(value) * (1.0 / 255.0)
        }

        Self::new(
            channel(color.r()),
            channel(color.g()),
            channel(color.b()),
            channel(color.a()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_channels_round_trip_through_float_colors() {
        let color = Color::from_argb(0x80, 0x12, 0x34, 0x56);
        assert_eq!(u32::from(color), 0x8012_3456);
        assert_eq!(Color4f::from(color).to_color(), color);
        assert_eq!(color.with_a(0xff), Color::from_rgb(0x12, 0x34, 0x56));
    }
}
