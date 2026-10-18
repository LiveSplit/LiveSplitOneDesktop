//! Non-Windows application window icons constructed from cached RGBA pixels.
//!
//! Each construction retains the original owned-pixel clone required by winit;
//! only decoding is process-cached by the lower app_icon service. No native window
//! is created, and decoding or icon-validation failure preserves the attributes.

use livesplit_gui::winit::{
    icon::{Icon, RgbaIcon},
    window::WindowAttributes,
};

use crate::platform::app_icon;

fn main_window_icon_rgba() -> Option<&'static (Vec<u8>, u32, u32)> {
    app_icon::decoded_rgba()
}

fn main_window_icon() -> Option<Icon> {
    let (rgba, width, height) = main_window_icon_rgba()?;
    RgbaIcon::new(rgba.clone(), *width, *height)
        .ok()
        .map(Into::into)
}

/// Attach a PNG-derived icon, retaining the input attributes on failure.
pub fn with_main_window_icon(attributes: WindowAttributes) -> WindowAttributes {
    let Some(icon) = main_window_icon() else {
        return attributes;
    };

    attributes.with_window_icon(Some(icon))
}
