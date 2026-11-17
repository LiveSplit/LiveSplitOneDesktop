//! Shared window-coordinate fallback and owned-window centering calculations.
//!
//! Owns geometry from the backend's observations, not native handles or ownership/modal
//! policy. Callers keep both windows valid on the UI thread and choose when to
//! position them. Failed observations leave the window unpositioned or use the
//! fallback position.

use crate::platform::{
    backend::NativeWindow,
    windowing::{MonitorBounds, NativeWindowOps},
};
use dpi::{PhysicalPosition, PhysicalSize};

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
        clamping_monitor(owner.monitor_bounds(), || window.monitor_bounds())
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

/// The monitor a window centered on its owner is kept inside: the owner's,
/// or the window's own when the owner is on no monitor. An owner on a monitor
/// whose bounds are unknown leaves the window unconstrained, rather than kept
/// inside a monitor it may not be centered on.
fn clamping_monitor(
    owner: MonitorBounds,
    window: impl FnOnce() -> MonitorBounds,
) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    match owner {
        MonitorBounds::NoMonitor => window().known(),
        owner => owner.known(),
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn fallback_surface_screen_position(window: &NativeWindow) -> PhysicalPosition<i32> {
    known_fallback_surface_screen_position(window).unwrap_or_else(|| window.surface_position())
}

/// Where the window's surface starts on screen, if the platform tells where
/// its windows are. Wayland does not, so there is none to compare windows by.
#[cfg(not(target_os = "macos"))]
pub(crate) fn known_fallback_surface_screen_position(
    window: &NativeWindow,
) -> Option<PhysicalPosition<i32>> {
    let surface_position = window.surface_position();
    window.outer_position().map(|outer_position| {
        PhysicalPosition::new(
            outer_position.x + surface_position.x,
            outer_position.y + surface_position.y,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER: MonitorBounds =
        MonitorBounds::Known(PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1080));
    const DIALOG: MonitorBounds = MonitorBounds::Known(
        PhysicalPosition::new(1920, 0),
        PhysicalSize::new(2560, 1440),
    );

    #[test]
    fn centered_windows_stay_on_their_owners_monitor_or_fall_back_only_without_one() {
        assert_eq!(clamping_monitor(OWNER, || DIALOG), OWNER.known());
        assert_eq!(
            clamping_monitor(MonitorBounds::NoMonitor, || DIALOG),
            DIALOG.known()
        );

        // The owner's monitor exists but its bounds are unknown: the dialog's
        // own monitor may be another one, so the dialog stays unconstrained.
        assert_eq!(clamping_monitor(MonitorBounds::Unknown, || DIALOG), None);
    }
}
