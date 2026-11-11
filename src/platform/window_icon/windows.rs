//! Windows application window icons loaded from the executable resource.
//!
//! The icon is described by its resource ordinal; the GUI's windowing backend
//! loads it when it creates a window. This owns no windows and no native icon
//! handles, and decoding for RGBA consumers is a separate service.

use livesplit_gui::WindowIcon;

/// The ordinal of the application icon resource the build script embeds in
/// the executable (`.ico` resource ID 1, as `app_icon` also reads it).
const MAIN_WINDOW_ICON_RESOURCE: u16 = 1;

/// The application icon for every window's title bar and task switcher entry.
pub fn main_window_icon() -> Option<WindowIcon> {
    Some(WindowIcon::from_resource(MAIN_WINDOW_ICON_RESOURCE))
}
