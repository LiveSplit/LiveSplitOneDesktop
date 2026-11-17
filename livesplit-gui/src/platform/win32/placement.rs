//! Where popups go: anchored to a point in another window, kept on screen.
//!
//! A popup opens with its top-left corner at a point in its anchor window's
//! drawable area. If it does not fit inside the work area of the monitor
//! showing that point, it flips to the other side of what it opens beside:
//! of the point (growing left or up instead), or horizontally of the span a
//! submenu's parent menu covers, so it opens left of that menu rather than
//! over it. If that does not fit either, it slides along the edge until it
//! does. Its size is its logical size at that monitor's scale. This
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
    platform::{
        win32::{
            procedure,
            window::{WindowData, scale_factor, surface_size},
        },
        windowing::PopupAnchor,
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
/// area, in that window's logical pixels, and what it opens beside there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Anchor {
    pub(crate) window: HWND,
    pub(crate) position: LogicalPosition<f64>,
    pub(crate) beside: PopupAnchor,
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

/// What placing a popup could not learn about its monitor, so it used a
/// fallback instead. The popup still opens either way.
#[derive(Debug, Default)]
pub(crate) struct MonitorFallbacks {
    /// Why the monitor's DPI is unknown; the popup is placed at 100 %.
    dpi: Option<io::Error>,
    /// Why the monitor's work area is unknown; the popup is left where it is
    /// anchored rather than constrained to an empty area.
    work_area: Option<io::Error>,
}

impl MonitorFallbacks {
    /// Whether every monitor query succeeded.
    pub(crate) fn is_empty(&self) -> bool {
        self.dpi.is_none() && self.work_area.is_none()
    }

    /// Report each fallback with its cause.
    pub(crate) fn report(&self) {
        if let Some(error) = &self.dpi {
            diagnostics::report(format_args!(
                "[popup] Cannot read a monitor's DPI, placing the popup at 100 %: {error}"
            ));
        }

        if let Some(error) = &self.work_area {
            diagnostics::report(format_args!(
                "[popup] Cannot read a monitor's work area, leaving the popup where it is anchored: {error}"
            ));
        }
    }
}

/// Place a popup of `logical_size` at `anchor`, with the monitor queries that
/// fell back, which the caller reports (see [`replace`] for why it decides).
pub(crate) fn place(
    anchor: Anchor,
    logical_size: LogicalSize<f64>,
) -> (Placement, MonitorFallbacks) {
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
    let flipped_end = flipped_end(point, anchor.beside, anchor_scale);

    let (work_area, dpi, fallbacks) = resolve_monitor(query_monitor(point));
    let scale_factor = scale_factor(dpi);
    let size = logical_size.to_physical::<u32>(scale_factor);

    let placement = Placement {
        position: constrain(point, flipped_end, size, work_area),
        size,
        scale_factor,
    };

    (placement, fallbacks)
}

/// Where a popup opening at `point` ends when it flips, on each axis. A point
/// anchor is one logical pixel, so a flipped popup ends at the far side of
/// that pixel, as winit's positioner placed it. A span ends at the point, so
/// a flipped popup ends where the span starts.
fn flipped_end(
    point: PhysicalPosition<i32>,
    beside: PopupAnchor,
    scale: f64,
) -> PhysicalPosition<i32> {
    let pixel = (scale.round() as i32).max(1);

    PhysicalPosition::new(
        match beside {
            PopupAnchor::Point => point.x + pixel,
            PopupAnchor::After { span } => point.x - (span * scale).round() as i32,
        },
        point.y + pixel,
    )
}

/// The popup position for `size` opening at `point`: there, or flipped to
/// end at `flipped_end`, the other side of its anchor, or slid along the
/// edge, so the popup stays inside `work_area` on each axis independently.
fn constrain(
    point: PhysicalPosition<i32>,
    flipped_end: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    work_area: Area,
) -> PhysicalPosition<i32> {
    PhysicalPosition::new(
        constrain_axis(
            point.x,
            flipped_end.x,
            size.width as i32,
            work_area.left,
            work_area.right,
        ),
        constrain_axis(
            point.y,
            flipped_end.y,
            size.height as i32,
            work_area.top,
            work_area.bottom,
        ),
    )
}

/// One axis of [`constrain`]: flip first, then slide, as in Wayland's
/// `xdg_positioner` (which winit's positioner implemented).
fn constrain_axis(point: i32, flipped_end: i32, extent: i32, min: i32, max: i32) -> i32 {
    let fits = |origin: i32| origin >= min && origin + extent <= max;

    if fits(point) {
        return point;
    }

    let flipped = flipped_end - extent;

    if fits(flipped) {
        return flipped;
    }

    // Larger than the work area: keep the leading edge visible.
    point.clamp(min, (max - extent).max(min))
}

/// What Windows says about the monitor showing a point: its work area (which
/// leaves out the taskbar) and its DPI, or why it could not say.
#[derive(Debug)]
struct MonitorQuery {
    work_area: Result<Area, io::Error>,
    dpi: Result<u32, io::Error>,
}

/// Ask Windows about the monitor showing `point`, or the nearest one.
fn query_monitor(point: PhysicalPosition<i32>) -> MonitorQuery {
    let mut info = MONITORINFO {
        cbSize: mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: empty_rect(),
        rcWork: empty_rect(),
        dwFlags: 0,
    };
    let (mut dpi, mut unused) = (USER_DEFAULT_SCREEN_DPI, USER_DEFAULT_SCREEN_DPI);

    // SAFETY: Finds a monitor by value; the nearest one always exists.
    let monitor = unsafe {
        MonitorFromPoint(
            POINT {
                x: point.x,
                y: point.y,
            },
            MONITOR_DEFAULTTONEAREST,
        )
    };

    // SAFETY: `info` is a writable MONITORINFO with its size set.
    let work_area = if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        Ok(Area {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        })
    } else {
        // Read before any other call can replace the thread's last error.
        Err(io::Error::last_os_error())
    };

    // SAFETY: Both DPI outputs are local and writable.
    let result = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused) };
    // The HRESULT carries its own error code.
    let dpi = if result < 0 {
        Err(io::Error::from_raw_os_error(result))
    } else {
        Ok(dpi)
    };

    MonitorQuery { work_area, dpi }
}

/// The work area and DPI to place a popup with, given what Windows said about
/// its monitor, and the fallbacks used where it could not say.
///
/// Both queries can fail while the display configuration changes. The popup
/// still opens: at 100 % without a DPI, and without a work area constrained
/// to nothing rather than to an empty area, since an unconstrained popup at
/// its anchor is better than one slid to the screen's origin.
fn resolve_monitor(query: MonitorQuery) -> (Area, u32, MonitorFallbacks) {
    let mut fallbacks = MonitorFallbacks::default();

    let dpi = query.dpi.unwrap_or_else(|error| {
        fallbacks.dpi = Some(error);
        USER_DEFAULT_SCREEN_DPI
    });

    let area = query.work_area.unwrap_or_else(|error| {
        fallbacks.work_area = Some(error);
        Area {
            left: i32::MIN / 2,
            top: i32::MIN / 2,
            right: i32::MAX / 2,
            bottom: i32::MAX / 2,
        }
    });

    (area, dpi, fallbacks)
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
///
/// This runs for every `WM_MOVE` of the anchor while it is dragged, so a
/// failure that lasts (the display configuration changing) is reported once
/// per popup until a placement succeeds again; reporting each one would
/// flood stderr and slow the drag down.
pub(crate) fn replace(hwnd: HWND, data: &WindowData, logical_size: LogicalSize<f64>) {
    let Some(anchor) = data.anchor.get() else {
        return;
    };

    let (placement, fallbacks) = place(anchor, logical_size);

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

    // Read before any other call can replace the thread's last error.
    let move_error = (!moved).then(io::Error::last_os_error);
    data.placing.set(false);

    if fallbacks.is_empty() && move_error.is_none() {
        data.placement_failures.succeeded();
        return;
    }

    if !data.placement_failures.failed() {
        return;
    }

    fallbacks.report();

    if let Some(error) = move_error {
        diagnostics::report(format_args!(
            "[popup] Cannot move a popup with its window: {error}"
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
    use crate::platform::win32::{placement::*, style::Frame};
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
            PhysicalPosition::new(x + 1, y + 1),
            PhysicalSize::new(width, height),
            WORK_AREA,
        )
    }

    fn popup_data() -> WindowData {
        let data = WindowData::new(Weak::new(), Frame::Popup, None, None);
        data.anchor.set(Some(Anchor {
            // No window: placement falls back to the screen's origin and the
            // nearest monitor, and moving the popup fails harmlessly.
            window: ptr::null_mut(),
            position: LogicalPosition::new(10.0, 20.0),
            beside: PopupAnchor::Point,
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
    fn a_popup_that_cannot_follow_its_anchor_reports_it_once() {
        let data = popup_data();

        // The popup has no window, so every move fails.
        replace(ptr::null_mut(), &data, LogicalSize::new(100.0, 50.0));
        replace(ptr::null_mut(), &data, LogicalSize::new(100.0, 50.0));

        // Both moves were recorded as one run of failures, which the first
        // one reported; the next failure would not report again.
        assert!(!data.placement_failures.failed());
    }

    #[test]
    fn monitors_windows_cannot_describe_fall_back_with_their_cause() {
        const INVALID_MONITOR_HANDLE: i32 = 1461;
        const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;

        let (area, dpi, fallbacks) = resolve_monitor(MonitorQuery {
            work_area: Err(io::Error::from_raw_os_error(INVALID_MONITOR_HANDLE)),
            dpi: Err(io::Error::from_raw_os_error(E_INVALIDARG)),
        });

        assert_eq!(dpi, USER_DEFAULT_SCREEN_DPI);
        // Unconstrained: any popup fits where it is anchored.
        assert_eq!(
            constrain(
                PhysicalPosition::new(5000, -3000),
                PhysicalPosition::new(5001, -2999),
                PhysicalSize::new(300, 200),
                area
            ),
            PhysicalPosition::new(5000, -3000)
        );
        // Each fallback keeps the error code of its own query.
        assert_eq!(
            fallbacks.work_area.and_then(|error| error.raw_os_error()),
            Some(INVALID_MONITOR_HANDLE)
        );
        assert_eq!(
            fallbacks.dpi.and_then(|error| error.raw_os_error()),
            Some(E_INVALIDARG)
        );
    }

    #[test]
    fn monitors_windows_describes_need_no_fallback() {
        let (area, dpi, fallbacks) = resolve_monitor(MonitorQuery {
            work_area: Ok(Area {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040,
            }),
            dpi: Ok(144),
        });

        assert_eq!(
            area,
            Area {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040
            }
        );
        assert_eq!(dpi, 144);
        assert!(fallbacks.is_empty());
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
    fn submenus_flip_to_the_left_of_their_parent_menu() {
        // A 300 px submenu opening at x = 1800, the right edge of a parent
        // menu spanning 1500..1800 at scale 2 (150 logical pixels).
        let point = PhysicalPosition::new(1800, 100);
        let end = flipped_end(point, PopupAnchor::After { span: 150.0 }, 2.0);
        assert_eq!(end, PhysicalPosition::new(1500, 102));
        assert_eq!(
            constrain(point, end, PhysicalSize::new(300, 200), WORK_AREA),
            PhysicalPosition::new(1500 - 300, 100)
        );

        // A point anchor flips around the point's pixel instead.
        assert_eq!(
            flipped_end(point, PopupAnchor::Point, 2.0),
            PhysicalPosition::new(1802, 102)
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
            PhysicalPosition::new(-99, 11),
            PhysicalSize::new(300, 200),
            left_monitor,
        );
        assert_eq!(position, PhysicalPosition::new(-100 + 1 - 300, 10));
    }
}
