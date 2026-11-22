//! Decode a retained editor image from its Core cache. Empty and undecodable data leave the control without an icon.
use livesplit_core::settings::{ImageCache, ImageId};
use livesplit_gui::graphics::Image as RasterImage;

pub fn decode_cached_icon(image_cache: &ImageCache, image_id: &ImageId) -> Option<RasterImage> {
    let image = image_cache.lookup(image_id)?;

    if image.is_empty() {
        return None;
    }

    RasterImage::from_encoded(image.data())
}
