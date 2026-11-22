//! Menu row and screen clearances shared by opening requests and scrollable menu content.
//! Measurements use logical pixels after conversion from the monitor's physical size.

/// The space above the first row and below the last, in logical pixels.
pub(crate) const MENU_PADDING: f32 = 6.0;

/// The space a menu that would not fit leaves free above and below it on
/// its monitor, in logical pixels, so it reads as a menu rather than as a
/// window covering the screen.
const MENU_SCREEN_MARGIN: f64 = 8.0;

/// How far one wheel line scrolls a menu, in logical pixels: one action
/// row, as the dropdown list scrolls by one of its rows.
pub(crate) const WHEEL_LINE_HEIGHT: f32 = 32.0;

/// The tallest a menu opening on a monitor `monitor_height` physical pixels
/// tall at `scale_factor` may be, in logical pixels: the monitor less
/// `MENU_SCREEN_MARGIN` above and below, but at least one row, so a menu
/// always shows something to scroll.
pub(crate) fn menu_height_limit(monitor_height: u32, scale_factor: f64) -> f64 {
    let rows = f64::from(monitor_height) / scale_factor - 2.0 * MENU_SCREEN_MARGIN;
    rows.max(f64::from(2.0 * MENU_PADDING + WHEEL_LINE_HEIGHT))
}
