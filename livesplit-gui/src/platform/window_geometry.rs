//! Shared window-coordinate fallback and owned-window centering calculations.
//!
//! Owns geometry from the backend's observations, not native handles or ownership/modal
//! policy. Callers keep both windows valid on the UI thread and choose when to
//! position them. Failed observations leave the window unpositioned or use the
//! fallback position.

use crate::platform::{backend::NativeWindow, windowing::NativeWindowOps};
use dpi::PhysicalPosition;

pub(crate) fn center_owned_window(window: &NativeWindow, owner: &NativeWindow) {
    let Some(owner_position) = owner.outer_position() else {
        return;
    };

    let owner_size = owner.outer_size();
    let window_size = window.outer_size();

    if owner_size.width == 0
        || owner_size.height == 0
        || window_size.width == 0
        || window_size.height == 0
    {
        return;
    }

    let owner_center_x = i64::from(owner_position.x) + i64::from(owner_size.width) / 2;
    let owner_center_y = i64::from(owner_position.y) + i64::from(owner_size.height) / 2;
    let mut x = owner_center_x - i64::from(window_size.width) / 2;
    let mut y = owner_center_y - i64::from(window_size.height) / 2;

    if let Some((monitor_position, monitor_size)) =
        owner.monitor_bounds().or_else(|| window.monitor_bounds())
    {
        let min_x = i64::from(monitor_position.x);
        let min_y = i64::from(monitor_position.y);
        let max_x = min_x + i64::from(monitor_size.width) - i64::from(window_size.width);
        let max_y = min_y + i64::from(monitor_size.height) - i64::from(window_size.height);
        x = x.clamp(min_x, max_x.max(min_x));
        y = y.clamp(min_y, max_y.max(min_y));
    }

    let Ok(x) = i32::try_from(x) else {
        return;
    };

    let Ok(y) = i32::try_from(y) else {
        return;
    };

    window.set_outer_position(PhysicalPosition::new(x, y));
}

pub(crate) fn fallback_surface_screen_position(window: &NativeWindow) -> PhysicalPosition<i32> {
    let surface_position = window.surface_position();

    if let Some(outer_position) = window.outer_position() {
        PhysicalPosition::new(
            outer_position.x + surface_position.x,
            outer_position.y + surface_position.y,
        )
    } else {
        surface_position
    }
}
