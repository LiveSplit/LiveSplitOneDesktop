//! Embedded-PNG application-icon decoding for non-Windows targets.
//!
//! The shared caller caches the owned RGBA result; this decoder owns no native
//! handles or windows. Cargo supplies the raster generated from the vector artwork.

use image::ImageFormat;

pub fn load_decoded_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let image = image::load_from_memory_with_format(
        include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png")),
        ImageFormat::Png,
    )
    .ok()?;
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some((rgba.into_raw(), width, height))
}
