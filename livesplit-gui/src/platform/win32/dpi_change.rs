//! Where an application window goes when its DPI changes.
//!
//! Windows suggests a rectangle with `WM_DPICHANGED`. On Windows 11 the
//! backend applies it as it is. Windows 10 suggests rectangles that do not
//! keep the window's logical size well and can leave the window on the
//! monitor it came from, whose DPI then no longer matches; winit's Windows
//! backend corrects them there, and this module carries that correction over
//! (from `apply_win10_dpi_adjustment` in `winit-win32/src/event_loop.rs` at
//! revision 10a1fdb of https://github.com/CryZe/winit, Apache License,
//! Version 2.0). Changes: the frame comes from the
//! backend's own styles, and the geometry is split into pure functions.
//!
//! The correction is applied on a best-effort basis: the maintainer has no
//! Windows 10 machine with differently scaled monitors to check it on. This
//! module owns the rectangle only; popups are placed by `placement`.

use crate::{
    diagnostics,
    platform::win32::{
        style::Frame,
        window::{WindowData, surface_size},
    },
};
use dpi::PhysicalSize;
use std::{io, mem, ptr};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, FALSE, HWND, POINT, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
            MonitorFromWindow,
        },
        System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        UI::{
            HiDpi::AdjustWindowRectExForDpi,
            WindowsAndMessaging::{GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetWindowLongW, IsZoomed},
        },
    },
    w,
};

/// The first build of Windows 11, which suggests usable rectangles itself.
const WINDOWS_11_BUILD: u32 = 22000;

/// Room for the build number string, in UTF-16 code units, terminator
/// included. Build numbers have five digits.
const BUILD_NUMBER_CAPACITY: usize = 16;

/// The outer rectangle `hwnd`, an application window with `data`, takes
/// after its DPI changed from `previous_scale` to `scale`, given the
/// rectangle Windows suggests.
pub(crate) fn rect_after_dpi_change(
    hwnd: HWND,
    data: &WindowData,
    suggested: RECT,
    previous_scale: f64,
    scale: f64,
    dpi: u32,
) -> RECT {
    if !is_windows_10() {
        return suggested;
    }

    // A maximized window keeps the size Windows gives it; scaling it again
    // would undo that.
    // SAFETY: Queries this thread's live window.
    let surface = if unsafe { IsZoomed(hwnd) } != 0 {
        surface_size(hwnd)
    } else {
        surface_size(hwnd)
            .to_logical::<f64>(previous_scale)
            .to_physical(scale)
    };

    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: Writes the cursor position into a local point.
    let dragged = data.pointer.in_move_loop() && unsafe { GetCursorPos(&mut cursor) } != 0;
    let rect = conservative_rect(
        suggested,
        frame_insets(hwnd, data.frame, dpi),
        surface,
        dragged.then_some(cursor.x),
    );

    onto_monitor_of(hwnd, rect)
}

/// How far a window's frame reaches beyond its drawable area on each side:
/// left, top, right and bottom, in physical pixels at `dpi`.
fn frame_insets(hwnd: HWND, frame: Frame, dpi: u32) -> RECT {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    // Undecorated windows claim their whole area as drawable area.
    if frame != Frame::Decorated {
        return rect;
    }

    // SAFETY: Reads the live window's styles and adjusts a local rectangle.
    let adjusted = unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        AdjustWindowRectExForDpi(&mut rect, style, FALSE, ex_style, dpi)
    };

    if adjusted == 0 {
        diagnostics::report(format_args!(
            "[window] Cannot measure the window frame for a DPI change: {}",
            io::Error::last_os_error()
        ));
    }

    RECT {
        left: -rect.left,
        top: -rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

/// The outer rectangle for a drawable area of `surface` whose top-left corner
/// is where the suggested rectangle puts it, with `insets` of frame around
/// it. While the user drags the window (the cursor is at `cursor_x`), it
/// keeps the cursor at the same relative position across the title bar.
fn conservative_rect(
    suggested: RECT,
    insets: RECT,
    surface: PhysicalSize<u32>,
    cursor_x: Option<i32>,
) -> RECT {
    let left = suggested.left;
    let top = suggested.top;
    let mut rect = RECT {
        left,
        top,
        right: left + insets.left + surface.width as i32 + insets.right,
        bottom: top + insets.top + surface.height as i32 + insets.bottom,
    };

    if let Some(cursor_x) = cursor_x {
        let suggested_width = f64::from(suggested.right - suggested.left);

        if suggested_width > 0.0 {
            let ratio = f64::from(cursor_x - suggested.left) / suggested_width;
            let width = f64::from(rect.right - rect.left);
            let bias = cursor_x - (ratio * width) as i32 - rect.left;
            rect.left += bias;
            rect.right += bias;
        }
    }

    rect
}

/// `rect`, moved onto the monitor with `hwnd`'s new DPI if it ended up on
/// another one, one pixel at a time away from the edge the two monitors
/// share.
fn onto_monitor_of(hwnd: HWND, mut rect: RECT) -> RECT {
    // SAFETY: Queries monitors for this live window and a local rectangle.
    let (target, current) = unsafe {
        (
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL),
            MonitorFromRect(&rect, MONITOR_DEFAULTTONULL),
        )
    };

    if target.is_null() || current.is_null() || target == current {
        return rect;
    }

    let (Some(wrong), Some(right)) = (monitor_rect(current), monitor_rect(target)) else {
        return rect;
    };

    let (dx, dy) = nudge(wrong, right);

    if (dx, dy) == (0, 0) {
        return rect;
    }

    // Bounded by the target monitor's size, so monitors that do not touch
    // cannot loop forever.
    let steps = (right.right - right.left) + (right.bottom - right.top);

    for _ in 0..steps {
        rect.left += dx;
        rect.right += dx;
        rect.top += dy;
        rect.bottom += dy;

        // SAFETY: Queries the monitor of a local rectangle.
        if unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) } == target {
            break;
        }
    }

    rect
}

fn monitor_rect(monitor: HMONITOR) -> Option<RECT> {
    // SAFETY: An all-zero MONITORINFO is valid output storage once its size
    // is set; the monitor handle came from Windows just now.
    let mut info: MONITORINFO = unsafe { mem::zeroed() };
    info.cbSize = mem::size_of::<MONITORINFO>() as u32;

    // SAFETY: As above.
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some(info.rcMonitor)
}

/// The direction, one pixel per axis, that moves a window from the `wrong`
/// monitor towards the `right` one across the edge they share.
fn nudge(wrong: RECT, right: RECT) -> (i32, i32) {
    let dx = if wrong.left == right.right {
        -1
    } else if wrong.right == right.left {
        1
    } else {
        0
    };
    let dy = if wrong.bottom == right.top {
        1
    } else if wrong.top == right.bottom {
        -1
    } else {
        0
    };
    (dx, dy)
}

/// Whether this is Windows 10 rather than 11, from the build number the
/// system records. Read on each DPI change, which is rare, so nothing is
/// cached. If it cannot be read, the system is treated as Windows 11, whose
/// suggestions need no correction.
fn is_windows_10() -> bool {
    let mut text = [0u16; BUILD_NUMBER_CAPACITY];
    let mut size = mem::size_of_val(&text) as u32;

    // SAFETY: The key and value names are NUL-terminated wide strings, and
    // `text` is writable for the size passed; the type restriction allows
    // only a string, which RegGetValueW terminates.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };

    if status != ERROR_SUCCESS {
        return false;
    }

    let length = text
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(text.len());
    String::from_utf16(&text[..length])
        .ok()
        .and_then(|build| build.trim().parse::<u32>().ok())
        .is_some_and(|build| build < WINDOWS_11_BUILD)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn tuple(rect: RECT) -> (i32, i32, i32, i32) {
        (rect.left, rect.top, rect.right, rect.bottom)
    }

    #[test]
    fn the_corrected_rect_keeps_the_suggested_corner_and_the_scaled_drawable_area() {
        // A frame of 8 pixels on the sides and bottom and 31 on top.
        let insets = rect(8, 31, 8, 8);
        let suggested = rect(100, 50, 700, 500);
        let surface = PhysicalSize::new(800, 600);

        assert_eq!(
            tuple(conservative_rect(suggested, insets, surface, None)),
            (100, 50, 100 + 8 + 800 + 8, 50 + 31 + 600 + 8)
        );
    }

    #[test]
    fn a_dragged_window_keeps_the_cursor_at_its_place_across_the_title_bar() {
        let suggested = rect(0, 0, 400, 300);
        // The cursor is a quarter of the way across the suggested window.
        let dragged = conservative_rect(
            suggested,
            rect(0, 0, 0, 0),
            PhysicalSize::new(800, 600),
            Some(100),
        );

        assert_eq!(dragged.right - dragged.left, 800);
        assert_eq!(100 - dragged.left, 200);
    }

    #[test]
    fn windows_move_across_the_edge_the_monitors_share() {
        let primary = rect(0, 0, 1920, 1080);
        let right = rect(1920, 0, 4480, 1440);
        let below = rect(0, 1080, 1920, 2160);

        assert_eq!(nudge(primary, right), (1, 0));
        assert_eq!(nudge(right, primary), (-1, 0));
        assert_eq!(nudge(primary, below), (0, 1));
        assert_eq!(nudge(below, primary), (0, -1));
        // Monitors that do not touch give no direction.
        assert_eq!(nudge(primary, rect(5000, 0, 6000, 1000)), (0, 0));
    }
}
