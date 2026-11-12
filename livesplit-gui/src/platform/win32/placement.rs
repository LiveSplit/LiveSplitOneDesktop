//! Where popups go: anchored to a point in another window, kept on screen.
//!
//! A popup opens with its top-left corner at a point in its anchor window's
//! drawable area. If it does not fit inside the work area of the monitor
//! showing that point, it flips to the other side of the point (growing left
//! or up instead), and if that does not fit either, it slides along the edge
//! until it does. Its size is its logical size at that monitor's scale. This
//! is the placement winit's positioner produced for the GUI's popups (anchor
//! and gravity at the corner, flip and slide on both axes), including the
//! CryZe fork's fix to constrain to the anchor's monitor rather than the one
//! the popup was on before.
//!
//! Windows does not move owned windows with their owner, so popups follow
//! their anchor window when it moves ([`follow`]), as winit's popups did.
//! This module owns placement only; which popups exist is the runner's
//! business.

use crate::{
    diagnostics,
    platform::win32::{
        procedure,
        window::{WindowData, scale_factor, surface_size},
    },
};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use std::{io, mem, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT, TRUE},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            EnumThreadWindows, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, USER_DEFAULT_SCREEN_DPI,
        },
    },
};

/// What a popup is placed against: a point in its anchor window's drawable
/// area, in that window's logical pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Anchor {
    pub(crate) window: HWND,
    pub(crate) position: LogicalPosition<f64>,
}

/// A popup's place on screen, in physical pixels of its monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub(crate) position: PhysicalPosition<i32>,
    pub(crate) size: PhysicalSize<u32>,
    /// The scale of the monitor the popup is placed on.
    pub(crate) scale_factor: f64,
}

/// A rectangle on screen in physical pixels: the monitor's work area, which
/// leaves out the taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// Place a popup of `logical_size` at `anchor`.
pub(crate) fn place(anchor: Anchor, logical_size: LogicalSize<f64>) -> Placement {
    // The anchor point belongs to the anchor window's coordinates and scale.
    // The popup's own scale is not a reliable input: before its first
    // placement, or after its anchor window moved, it may be on another
    // monitor.
    let mut origin = POINT { x: 0, y: 0 };

    // SAFETY: Converts a local point for the live anchor window; on failure
    // the origin stays at the screen's origin.
    unsafe { ClientToScreen(anchor.window, &mut origin) };

    let anchor_scale = anchor_scale(anchor.window);
    let offset = anchor.position.to_physical::<i32>(anchor_scale);
    let point = PhysicalPosition::new(origin.x + offset.x, origin.y + offset.y);
    // The anchor is one logical pixel, so a flipped popup ends at the far
    // side of that pixel, as winit's positioner placed it.
    let anchor_extent = (anchor_scale.round() as i32).max(1);

    let (work_area, dpi) = monitor_at(point);
    let scale_factor = scale_factor(dpi);
    let size = logical_size.to_physical::<u32>(scale_factor);

    Placement {
        position: constrain(point, anchor_extent, size, work_area),
        size,
        scale_factor,
    }
}

/// The popup position for `size` anchored at `point`: at the point, or
/// flipped to the other side of the anchor, or slid along the edge, so the
/// popup stays inside `work_area` on each axis independently.
fn constrain(
    point: PhysicalPosition<i32>,
    anchor_extent: i32,
    size: PhysicalSize<u32>,
    work_area: Area,
) -> PhysicalPosition<i32> {
    PhysicalPosition::new(
        constrain_axis(
            point.x,
            anchor_extent,
            size.width as i32,
            work_area.left,
            work_area.right,
        ),
        constrain_axis(
            point.y,
            anchor_extent,
            size.height as i32,
            work_area.top,
            work_area.bottom,
        ),
    )
}

/// One axis of [`constrain`]: flip first, then slide, as in Wayland's
/// `xdg_positioner` (which winit's positioner implemented).
fn constrain_axis(point: i32, anchor_extent: i32, extent: i32, min: i32, max: i32) -> i32 {
    let fits = |origin: i32| origin >= min && origin + extent <= max;

    if fits(point) {
        return point;
    }

    let flipped = point + anchor_extent - extent;

    if fits(flipped) {
        return flipped;
    }

    // Larger than the work area: keep the leading edge visible.
    point.clamp(min, (max - extent).max(min))
}

/// The work area and DPI of the monitor showing `point`, or the nearest one.
fn monitor_at(point: PhysicalPosition<i32>) -> (Area, u32) {
    let mut info = MONITORINFO {
        cbSize: mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: empty_rect(),
        rcWork: empty_rect(),
        dwFlags: 0,
    };
    let (mut dpi, mut unused) = (USER_DEFAULT_SCREEN_DPI, USER_DEFAULT_SCREEN_DPI);

    // SAFETY: The nearest monitor always exists. `info` is a writable
    // MONITORINFO with its size set; the DPI outputs are local. The monitor
    // information is read last, so a failure's error code is still the
    // thread's last error when it is reported.
    let (dpi_result, found) = unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: point.x,
                y: point.y,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        (
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused),
            GetMonitorInfoW(monitor, &mut info) != 0,
        )
    };

    // Both can fail while the display configuration changes. The popup still
    // opens, so each failure is reported with its fallback rather than
    // failing the placement.
    if dpi_result < 0 {
        diagnostics::report(format_args!(
            "[popup] Cannot read a monitor's DPI, placing the popup at 100 %: {}",
            io::Error::from_raw_os_error(dpi_result)
        ));
        dpi = USER_DEFAULT_SCREEN_DPI;
    }

    // Without monitor information, constrain to nothing rather than to an
    // empty area: an unconstrained popup at its anchor is better than one
    // slid to the screen's origin.
    let work = if found {
        info.rcWork
    } else {
        diagnostics::report(format_args!(
            "[popup] Cannot read a monitor's work area, leaving the popup where it is anchored: {}",
            io::Error::last_os_error()
        ));

        RECT {
            left: i32::MIN / 2,
            top: i32::MIN / 2,
            right: i32::MAX / 2,
            bottom: i32::MAX / 2,
        }
    };

    (
        Area {
            left: work.left,
            top: work.top,
            right: work.right,
            bottom: work.bottom,
        },
        dpi,
    )
}

fn empty_rect() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

/// The scale of `hwnd`, a popup's anchor window, as the backend last reported
/// it to the runner, which is the scale the anchor point is in.
///
/// `GetDpiForWindow` is not used for the backend's own windows: while the
/// anchor handles `WM_DPICHANGED`, its own move to the suggested rectangle
/// sends `WM_MOVE` (and so [`follow`]) before `GetDpiForWindow` reports the
/// new DPI, and the anchor point would be converted with the old scale (200
/// logical pixels becoming 200 instead of 400 physical ones at 200 %).
/// winit's Windows backend passes its stored scale for the same reason.
fn anchor_scale(hwnd: HWND) -> f64 {
    procedure::window_data(hwnd).map_or_else(
        || scale_factor(window_dpi(hwnd)),
        |data| data.scale_factor.get(),
    )
}

fn window_dpi(hwnd: HWND) -> u32 {
    // SAFETY: Queries a live window of this thread; zero means none.
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => USER_DEFAULT_SCREEN_DPI,
        dpi => dpi,
    }
}

/// Place `hwnd`, a popup with `data`, again from its anchor, keeping its
/// logical size. Called when its anchor window moved or its own scale
/// changed.
pub(crate) fn replace(hwnd: HWND, data: &WindowData, logical_size: LogicalSize<f64>) {
    let Some(anchor) = data.anchor.get() else {
        return;
    };

    let placement = place(anchor, logical_size);

    // The popup's scale is left alone here: when the move takes it onto a
    // monitor with another scale, Windows sends `WM_DPICHANGED` from inside
    // `SetWindowPos`, and that handler reports the change to the runner only
    // if the scale it has differs from the new one. Storing the new scale
    // first would hide the change, and the runner would keep drawing the
    // popup at the old scale. `placing` tells that handler the popup is
    // already sized for the new monitor.
    data.placing.set(true);

    // SAFETY: Moves and resizes this thread's live popup without activating
    // it or changing its z-order.
    let moved = unsafe {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            placement.position.x,
            placement.position.y,
            placement.size.width as i32,
            placement.size.height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    } != 0;

    data.placing.set(false);

    if !moved {
        diagnostics::report(format_args!(
            "[popup] Cannot move a popup with its window: {}",
            io::Error::last_os_error()
        ));
    }
}

/// The logical size to place a popup again at after its scale changed from
/// `previous`, given its drawable area `surface`; None while [`replace`]
/// itself is moving it. That placement already sized the popup for the
/// monitor it is moving to, and its surface may already have the new
/// physical size, which the old scale would turn into a wrong logical size.
pub(crate) fn size_after_scale_change(
    data: &WindowData,
    surface: PhysicalSize<u32>,
    previous: f64,
) -> Option<LogicalSize<f64>> {
    (!data.placing.get()).then(|| surface.to_logical(previous))
}

/// Move the popups anchored to `moved` along with it. Each popup's own move
/// moves the popups anchored to it in turn.
pub(crate) fn follow(moved: HWND) {
    // Collect first: moving windows while Windows enumerates them would send
    // messages from inside the enumeration.
    let mut followers = Vec::new();

    unsafe extern "system" fn collect(hwnd: HWND, followers: LPARAM) -> i32 {
        // SAFETY: `followers` is the vector passed below, alive for the whole
        // enumeration and used by nothing else meanwhile.
        let followers = unsafe { &mut *(followers as *mut Vec<HWND>) };
        followers.push(hwnd);
        TRUE
    }

    // SAFETY: Enumerates this thread's top-level windows with a callback
    // that only records them.
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(collect),
            (&mut followers as *mut Vec<HWND>) as LPARAM,
        );
    }

    for hwnd in followers {
        let Some(data) = procedure::window_data(hwnd) else {
            continue;
        };

        if data
            .anchor
            .get()
            .is_some_and(|anchor| anchor.window == moved)
        {
            let scale = data.scale_factor.get();
            let size = surface_size(hwnd).to_logical(scale);
            replace(hwnd, &data, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::win32::style::Frame;
    use std::rc::Weak;

    const WORK_AREA: Area = Area {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    fn at(x: i32, y: i32, width: u32, height: u32) -> PhysicalPosition<i32> {
        constrain(
            PhysicalPosition::new(x, y),
            1,
            PhysicalSize::new(width, height),
            WORK_AREA,
        )
    }

    fn popup_data() -> WindowData {
        let data = WindowData::new(Weak::new(), Frame::Popup, None);
        data.anchor.set(Some(Anchor {
            // No window: placement falls back to the screen's origin and the
            // nearest monitor, and moving the popup fails harmlessly.
            window: ptr::null_mut(),
            position: LogicalPosition::new(10.0, 20.0),
        }));
        data
    }

    #[test]
    fn placing_a_popup_leaves_its_scale_change_to_the_dpi_message() {
        // A scale no monitor has, so a placement storing its monitor's scale
        // would be visible.
        const UNUSUAL_SCALE: f64 = 3.25;

        let data = popup_data();
        data.scale_factor.set(UNUSUAL_SCALE);

        replace(ptr::null_mut(), &data, LogicalSize::new(100.0, 50.0));

        assert_eq!(data.scale_factor.get(), UNUSUAL_SCALE);
        assert!(!data.placing.get());
    }

    #[test]
    fn popups_are_placed_again_after_scale_changes_they_did_not_cause() {
        let data = popup_data();
        let surface = PhysicalSize::new(200, 100);

        // Windows moved the popup to another scale (a display setting
        // changed): keep its logical size at the old scale.
        assert_eq!(
            size_after_scale_change(&data, surface, 2.0),
            Some(LogicalSize::new(100.0, 50.0))
        );

        // Its own placement moved it: that placement already sized it.
        data.placing.set(true);
        assert_eq!(size_after_scale_change(&data, surface, 2.0), None);
    }

    #[test]
    fn popups_that_fit_open_at_their_anchor() {
        assert_eq!(at(100, 200, 300, 400), PhysicalPosition::new(100, 200));
    }

    #[test]
    fn popups_flip_to_the_other_side_of_the_anchor_near_an_edge() {
        // Near the bottom: grows upward, ending at the anchor pixel.
        assert_eq!(
            at(100, 900, 300, 400),
            PhysicalPosition::new(100, 901 - 400)
        );
        // Near the right edge: grows to the left.
        assert_eq!(
            at(1800, 100, 300, 200),
            PhysicalPosition::new(1801 - 300, 100)
        );
    }

    #[test]
    fn popups_slide_when_neither_side_fits() {
        // Too tall for either side of a mid-screen anchor.
        assert_eq!(
            at(100, 500, 300, 900),
            PhysicalPosition::new(100, 1040 - 900)
        );
        // Larger than the work area: the top-left stays visible.
        assert_eq!(at(100, 500, 300, 2000), PhysicalPosition::new(100, 0));
    }

    #[test]
    fn work_areas_off_the_origin_constrain_too() {
        // A second monitor to the left of the primary one.
        let left_monitor = Area {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let position = constrain(
            PhysicalPosition::new(-100, 10),
            1,
            PhysicalSize::new(300, 200),
            left_monitor,
        );
        assert_eq!(position, PhysicalPosition::new(-100 + 1 - 300, 10));
    }
}
