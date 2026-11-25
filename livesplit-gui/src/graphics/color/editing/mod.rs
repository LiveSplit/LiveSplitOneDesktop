//! Color values, RGB/HSV conversion, hex notation and immutable picker swatches.
//!
//! Owns windowless color operations, not widget state, painting or preferences.
//! Values keep their channel ranges and clamping; canvas conversion is a
//! value operation and does not create a surface, font service or native resource.

use crate::graphics::Color;
use std::fmt;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorValue {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorValue {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
    }

    pub fn to_color(self) -> Color {
        Color::from_argb(
            (clamp_unit(self.a) * 255.0).round() as u8,
            (clamp_unit(self.r) * 255.0).round() as u8,
            (clamp_unit(self.g) * 255.0).round() as u8,
            (clamp_unit(self.b) * 255.0).round() as u8,
        )
    }

    pub fn with_rgb(self, r: f32, g: f32, b: f32) -> Self {
        Self {
            r: clamp_unit(r),
            g: clamp_unit(g),
            b: clamp_unit(b),
            a: self.a,
        }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self {
            a: clamp_unit(a),
            ..self
        }
    }
}

/// CSS hex notation for a complete color, including a trailing alpha byte
/// when translucent. Quantize for display only; editing retains the floats.
impl fmt::Display for ColorValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let color = self.to_color();
        write!(f, "#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())?;
        if self.a < 1.0 {
            write!(f, "{:02X}", color.a())?;
        }
        Ok(())
    }
}

/// Keep the exact RGB until an RGB-affecting edit. Hue at zero saturation and
/// saturation at black cannot be recovered from RGB; both remain editable so
/// a user can choose a hue first and then drag out of white, gray or black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickedColor {
    color: ColorValue,
    hue: f32,
    saturation: f32,
    value: f32,
}

impl PickedColor {
    pub fn new(color: ColorValue) -> Self {
        let (hue, saturation, value) = rgb_to_hsv(color);
        Self {
            color,
            hue,
            saturation,
            value,
        }
    }

    pub fn color(self) -> ColorValue {
        self.color
    }

    /// A precise RGB edit keeps the last meaningful chromatic coordinates.
    pub fn with_color(self, color: ColorValue) -> Self {
        if (self.color.r, self.color.g, self.color.b) == (color.r, color.g, color.b) {
            return Self { color, ..self };
        }
        let mut next = Self::new(color);
        if next.saturation == 0.0 {
            next.hue = self.hue;
        }
        if next.value == 0.0 {
            next.saturation = self.saturation;
        }
        next
    }

    pub(crate) fn hsv(self) -> (f32, f32, f32) {
        (self.hue, self.saturation, self.value)
    }

    pub(crate) fn with_hsv(mut self, h: f32, s: f32, v: f32) -> Self {
        if (h, s, v) == (self.hue, self.saturation, self.value) {
            return self;
        }
        let (r, g, b) = hsv_to_rgb(h, s, v);
        self.color = self.color.with_rgb(r, g, b);
        (self.hue, self.saturation, self.value) = (h, s, v);
        self
    }
}

impl Default for ColorValue {
    fn default() -> Self {
        Self::new(1.0, 1.0, 1.0, 1.0)
    }
}

// A single declaration binds each stable palette identity to its RGB and grid
// order. A new identity also needs a translated name in the application.
macro_rules! preset_colors {
    ($($name:ident = ($r:literal, $g:literal, $b:literal)),+ $(,)?) => {
        /// A named color in the standard picker palette, in display order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum PresetColor { $($name),+ }

        impl PresetColor {
            pub const ALL: &'static [Self] = &[$(Self::$name),+];

            pub const fn color(self) -> ColorValue {
                PREDEFINED_COLORS[self as usize]
            }
        }

        pub const PREDEFINED_COLORS: [ColorValue; PresetColor::ALL.len()] =
            [$(ColorValue::from_rgb8($r, $g, $b)),+];
    };
}

preset_colors! {
    Red = (244, 67, 54),
    Pink = (233, 30, 99),
    Purple = (156, 39, 176),
    DeepPurple = (103, 58, 183),
    Indigo = (63, 81, 181),
    Blue = (33, 150, 243),
    LightBlue = (3, 169, 244),
    Cyan = (0, 188, 212),
    Teal = (0, 150, 136),
    Green = (76, 175, 80),
    LightGreen = (139, 195, 74),
    Lime = (205, 220, 57),
    Yellow = (255, 235, 59),
    Amber = (255, 193, 7),
    Orange = (255, 152, 0),
    DeepOrange = (255, 87, 34),
    Brown = (121, 85, 72),
    Grey = (158, 158, 158),
    BlueGrey = (96, 125, 139),
    Black = (0, 0, 0),
    White = (255, 255, 255),
}

pub fn rgb_to_hsv(color: ColorValue) -> (f32, f32, f32) {
    let max = color.r.max(color.g).max(color.b);
    let min = color.r.min(color.g).min(color.b);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == color.r {
        let section = (color.g - color.b) / delta;
        60.0 * section.rem_euclid(6.0)
    } else if max == color.g {
        60.0 * (((color.b - color.r) / delta) + 2.0)
    } else {
        60.0 * (((color.r - color.g) / delta) + 4.0)
    };

    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    (hue, saturation, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let hue = h.rem_euclid(360.0);
    let c = clamp_unit(v) * clamp_unit(s);
    let x = c * (1.0 - (((hue / 60.0) % 2.0) - 1.0).abs());
    let m = clamp_unit(v) - c;
    let (r, g, b) = if hue < 60.0 {
        (c, x, 0.0)
    } else if hue < 120.0 {
        (x, c, 0.0)
    } else if hue < 180.0 {
        (0.0, c, x)
    } else if hue < 240.0 {
        (0.0, x, c)
    } else if hue < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (r + m, g + m, b + m)
}

pub fn parse_hex(hex: &str) -> Option<(f32, f32, f32)> {
    let digits = hex.trim().trim_start_matches('#');
    if !matches!(digits.len(), 3 | 6) {
        return None;
    }
    let color = parse_digits(digits)?;
    Some((color.r, color.g, color.b))
}

impl ColorValue {
    /// Read a whole CSS hex color from a clipboard or an accessibility value.
    /// Missing alpha means opaque. The channel field uses RGB-only notation
    /// because it edits opacity independently.
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.trim();
        parse_digits(text.strip_prefix('#').unwrap_or(text))
    }
}

fn parse_digits(digits: &str) -> Option<ColorValue> {
    if !matches!(digits.len(), 3 | 4 | 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    let rgba = match digits.len() {
        3 | 4 => {
            let short = if digits.len() == 3 {
                (number << 4) | 0xf
            } else {
                number
            };
            let [r, g, b, a] = [12, 8, 4, 0].map(|shift| ((short >> shift) & 0xf) as u8 * 17);
            [r, g, b, a]
        }
        6 => ((number << 8) | 0xff).to_be_bytes(),
        8 => number.to_be_bytes(),
        _ => return None,
    };
    let [r, g, b, a] = rgba;
    Some(ColorValue::from_rgb8(r, g, b).with_alpha(f32::from(a) / 255.0))
}

/// RGB-only notation for a field whose opacity is edited separately.
pub fn format_hex(color: ColorValue) -> String {
    color.with_alpha(1.0).to_string()
}

pub(crate) fn clamp_unit(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}
