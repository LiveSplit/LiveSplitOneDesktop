//! Windows application window icons loaded from the executable resource.
//!
//! This retains the existing separate resource-icon cache and clones only the
//! icon handle for window attributes. It owns no windows; native icon lifetime
//! remains managed by winit and decoding for RGBA consumers is a separate service.

use livesplit_gui::winit::{icon::Icon, platform::windows::WinIcon, window::WindowAttributes};

fn main_window_icon() -> Option<&'static Icon> {
    // This module uses OnceLock only for the Windows resource-icon cache.
    // Keep its import here so other targets do not get an unused import.
    use std::sync::OnceLock;

    static WINDOW_ICON: OnceLock<Option<Icon>> = OnceLock::new();

    WINDOW_ICON
        .get_or_init(|| WinIcon::from_resource(1, None).ok().map(Into::into))
        .as_ref()
}

/// Attach the cached resource icon, retaining the input attributes on failure.
pub fn with_main_window_icon(attributes: WindowAttributes) -> WindowAttributes {
    let Some(icon) = main_window_icon().cloned() else {
        return attributes;
    };

    attributes.with_window_icon(Some(icon))
}
