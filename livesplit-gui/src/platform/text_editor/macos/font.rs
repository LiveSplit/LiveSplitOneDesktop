//! The private, memory-backed AppKit face of native text fields.
//!
//! The descriptor owns the same immutable face used by the Skia renderer, so
//! native text matches the retained text around it. Each native size is
//! created only at preparation or an actual caller-style change.

use crate::GuiResult;
use livesplit_core::rendering::TEXT_FONT;
use objc2::rc::Retained;
use objc2_app_kit::NSFont;
use objc2_core_foundation::{CFData, CFNumber, CFRetained};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontManagerCreateFontDescriptorFromData,
    kMonospacedNumbersSelector, kNumberSpacingType,
};
use std::{io, ptr};

pub(crate) struct Face(CFRetained<CTFontDescriptor>);

impl Face {
    pub(crate) fn new() -> GuiResult<Self> {
        let data = CFData::from_bytes(TEXT_FONT);
        // SAFETY: Immutable bundled bytes are valid for this retained CFData.
        // CoreText copies/retains its descriptor's data; no registration occurs.
        let descriptor = unsafe { CTFontManagerCreateFontDescriptorFromData(&data) }
            .ok_or_else(|| io::Error::other("cannot decode the bundled UI font"))?;
        Ok(Self(descriptor))
    }

    pub(crate) fn at(&self, size: f32) -> GuiResult<Retained<NSFont>> {
        if !size.is_finite() || size <= 0.0 {
            return Err(io::Error::other("native UI font size must be finite and positive").into());
        }
        // SAFETY: Descriptor is retained; null requests the identity transform.
        let font = unsafe { CTFont::with_font_descriptor(&self.0, f64::from(size), ptr::null()) };
        let native: &NSFont = font.as_ref();
        Ok(native.into())
    }
}

/// `font` at its size with every digit equally wide, as the retained
/// renderer draws fields with tabular numbers (OpenType `tnum`). CoreText
/// takes the feature as Apple's number-spacing selector and applies it as
/// `tnum` to OpenType faces such as the bundled one.
pub(crate) fn with_tabular_numbers(font: &NSFont) -> Retained<NSFont> {
    let font: &CTFont = font.as_ref();
    // The selector constant is unsigned, but CoreText takes both identifiers
    // as CFNumbers; its value, zero, fits either type.
    let monospaced = CFNumber::new_i32(kMonospacedNumbersSelector as i32);
    let spacing = CFNumber::new_i32(kNumberSpacingType);
    // SAFETY: The font and both numbers are live CoreFoundation objects for
    // these calls; CoreText returns a retained copy of the font's descriptor
    // and of that descriptor with the feature, leaving the originals intact.
    let tabular = unsafe {
        font.font_descriptor()
            .copy_with_feature(&spacing, &monospaced)
    };
    // SAFETY: The descriptor is retained; null requests the identity
    // transform, and the size is the live font's own.
    let tabular = unsafe { CTFont::with_font_descriptor(&tabular, font.size(), ptr::null()) };
    let native: &NSFont = tabular.as_ref();
    native.into()
}
