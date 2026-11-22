//! Resolved text-caret thickness, independent of native queries and blink timing.
//!
//! Widths use logical pixels so the same style scales with its receiving window.
//! The positive integer matches system accessibility preferences; callers can
//! still supply fractional widths directly in a custom text-input style.

use std::num::NonZeroU32;

/// A positive preferred width for text insertion carets, in logical pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaretWidth(NonZeroU32);

impl CaretWidth {
    /// The established one-logical-pixel caret, used without a native preference.
    pub const DEFAULT: Self = Self(NonZeroU32::MIN);

    /// Reject zero instead of allowing a native failure to hide the caret.
    pub const fn new(logical_pixels: u32) -> Option<Self> {
        match NonZeroU32::new(logical_pixels) {
            Some(width) => Some(Self(width)),
            None => None,
        }
    }

    /// Resolve once when constructing a style; the canvas applies window scaling.
    pub fn logical_pixels(self) -> f32 {
        self.0.get() as f32
    }
}

impl Default for CaretWidth {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_positive_and_preserve_the_requested_logical_thickness() {
        assert_eq!(CaretWidth::new(0), None);
        assert_eq!(CaretWidth::default().logical_pixels(), 1.0);

        for width in [1, 2, 8, 20] {
            assert_eq!(
                CaretWidth::new(width).unwrap().logical_pixels(),
                width as f32
            );
        }
    }
}
