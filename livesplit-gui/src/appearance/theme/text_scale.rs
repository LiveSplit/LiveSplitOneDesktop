//! Preferred UI text size in logical units, sampled independently of display DPI.
//! Callers resolve design sizes once when constructing or measuring controls.
//! Window and timer-layout scaling belong to their respective renderers.

/// A validated text multiplier. Store the bits of a positive finite float so
/// appearance snapshots can compare exactly when deciding whether to relayout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextScale(u32);

impl TextScale {
    /// The original typography when a desktop supplies no preference.
    pub const DEFAULT: Self = Self(1.0_f32.to_bits());

    /// Accept a finite, positive factor representable in logical coordinates.
    /// Invalid observations cannot replace a known working size.
    pub fn new(factor: f64) -> Option<Self> {
        let factor = factor as f32;
        (factor.is_finite() && factor > 0.0).then(|| Self(factor.to_bits()))
    }

    /// Larger fonts need more space for labels that normally fit a single line.
    pub fn is_enlarged(self) -> bool {
        f32::from_bits(self.0) > 1.0
    }

    /// Convert a design size to logical pixels, before any canvas transform.
    pub fn apply(self, logical_size: f32) -> f32 {
        logical_size * f32::from_bits(self.0)
    }

    /// Grow a text-bearing control while keeping its original usable extent
    /// when the desktop requests smaller fonts.
    pub fn control_extent(self, minimum: f32) -> f32 {
        self.apply(minimum).max(minimum)
    }
}

impl Default for TextScale {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_scale_rejects_non_renderable_values_and_preserves_fractional_sizes() {
        for invalid in [
            0.0,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::MAX,
            f64::MIN_POSITIVE,
        ] {
            assert!(TextScale::new(invalid).is_none());
        }
        for factor in [0.75, 1.0, 1.25, 2.25] {
            assert_eq!(
                TextScale::new(factor).unwrap().apply(14.0),
                14.0 * factor as f32
            );
        }
    }
}
