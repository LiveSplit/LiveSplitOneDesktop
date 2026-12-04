//! Menu row and screen clearances shared by opening requests and scrollable menu content.
//! Measurements use logical pixels after conversion from the monitor's physical size.

/// Horizontal padding around ordinary text labels, in logical pixels.
pub(crate) const LABEL_MARGIN: f32 = 14.0;

/// The leading column including the gap between a menu icon and its label.
const ICON_COLUMN_WIDTH: f32 = 28.0;

pub(crate) const fn label_x(has_icons: bool) -> f32 {
    LABEL_MARGIN + if has_icons { ICON_COLUMN_WIDTH } else { 0.0 }
}

/// Compact text and link menus reserve the icon column in addition to their
/// usual label space so adding artwork cannot shorten localized captions.
pub(crate) const fn compact_menu_width(has_icons: bool) -> f64 {
    const LABEL_WIDTH: f32 = 160.0;
    (label_x(has_icons) + LABEL_WIDTH + LABEL_MARGIN) as f64
}

/// Logical height of the gap containing a divider between action groups.
pub(crate) const SEPARATOR_HEIGHT: f32 = 10.0;

/// The space above the first row and below the last, in logical pixels.
pub(crate) const MENU_PADDING: f32 = 6.0;

/// The space a menu that would not fit leaves free above and below it on
/// its monitor, in logical pixels, so it reads as a menu rather than as a
/// window covering the screen.
const MENU_SCREEN_MARGIN: f64 = 8.0;

/// The height of an action or submenu row at the default text size, in
/// logical pixels. Larger text grows it through `TextScale::control_extent`.
pub(crate) const ACTION_ROW_HEIGHT: f32 = 32.0;

/// How far one wheel line scrolls a menu, in logical pixels: one action row
/// at the default text size, as the dropdown list scrolls by one of its rows.
/// It stays fixed when larger text makes the rows taller.
pub(crate) const WHEEL_LINE_HEIGHT: f32 = ACTION_ROW_HEIGHT;

/// The tallest a menu opening on a monitor `monitor_height` physical pixels
/// tall at `scale_factor` may be, in logical pixels: the monitor less
/// `MENU_SCREEN_MARGIN` above and below, but at least one row, so a menu
/// always shows something to scroll.
pub(crate) fn menu_height_limit(monitor_height: u32, scale_factor: f64) -> f64 {
    let rows = f64::from(monitor_height) / scale_factor - 2.0 * MENU_SCREEN_MARGIN;
    rows.max(f64::from(2.0 * MENU_PADDING + WHEEL_LINE_HEIGHT))
}
