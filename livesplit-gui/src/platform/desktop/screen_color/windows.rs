//! A user-initiated Win32 sampler over one frozen virtual-desktop snapshot.
//! The overlay owns input until selection, Escape or deactivation. Pixels stay
//! in a temporary GDI bitmap. Only the selected opaque RGB triple leaves it.

use crate::{
    BackgroundExecutor, BackgroundTask,
    graphics::color::editing::ColorValue,
    platform::{backend::NativeWindow, desktop::screen_color::Answer},
};
use std::{cell::Cell, io, ptr};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BLACK_BRUSH, BeginPaint, BitBlt, CAPTUREBLT, CLR_INVALID, CreateCompatibleBitmap,
            CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint, FillRect, FrameRect, GetDC,
            GetMonitorInfoW, GetPixel, GetStockObject, HBITMAP, HDC, HGDIOBJ, InvalidateRect,
            MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint, PAINTSTRUCT, ReleaseDC, SRCCOPY,
            SelectObject, StretchBlt, WHITE_BRUSH,
        },
        UI::{
            Input::KeyboardAndMouse::{
                SetFocus, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
            },
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos,
                GetForegroundWindow, GetMessageW, GetSystemMetrics, HTCLIENT, IDC_CROSS,
                LoadCursorW, MSG, PostMessageW, PostQuitMessage, SM_CXVIRTUALSCREEN,
                SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SetCursor,
                SetCursorPos, SetForegroundWindow, ShowWindow, WM_CLOSE, WM_DISPLAYCHANGE,
                WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSEMOVE, WM_NCHITTEST, WM_NULL, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};

/// Desktop pixels across the loupe. Odd dimensions put a single source pixel
/// under the center reticle.
const CELLS: i32 = 11;
/// Screen pixels per magnified desktop pixel. Eight makes each cell large
/// enough to tell neighboring colors apart while keeping the loupe small.
const ZOOM: i32 = 8;
/// The loupe's side in physical screen pixels (88 with the values above).
const SIDE: i32 = CELLS * ZOOM;
/// Physical pixels between the cursor hotspot and the loupe, so the loupe
/// never hides the pixel being picked or the crosshair cursor itself.
const GAP: i32 = 16;
/// SetWindowSubclass identifies a subclass by its procedure and this ID. The
/// overlay installs only one subclass, so any fixed value is unique.
const SUBCLASS: usize = 1;

pub(crate) fn pick_color(
    owner: &NativeWindow,
    executor: &BackgroundExecutor,
) -> BackgroundTask<Answer> {
    // Like a native chooser, the sampler pumps messages on the owner thread.
    let result = sample(owner.hwnd()).map_err(|e| e.to_string());
    executor.spawn(async move { result })
}

struct Snapshot {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Snapshot {
    fn capture() -> io::Result<Self> {
        // SAFETY: GetDC(NULL) borrows the screen DC on this thread. Copy the
        // virtual desktop before showing our overlay, including layered windows.
        // Partial construction is covered by Snapshot's Drop and ReleaseDC.
        unsafe {
            let screen = GetDC(ptr::null_mut());
            if screen.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut snap = Self {
                dc: CreateCompatibleDC(screen),
                bitmap: ptr::null_mut(),
                previous: ptr::null_mut(),
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            };
            let result = (|| {
                if snap.dc.is_null() {
                    return Err(io::Error::last_os_error());
                }
                snap.bitmap = CreateCompatibleBitmap(screen, snap.width, snap.height);
                if snap.bitmap.is_null() {
                    return Err(io::Error::last_os_error());
                }
                snap.previous = SelectObject(snap.dc, snap.bitmap);
                if snap.previous.is_null()
                    || BitBlt(
                        snap.dc,
                        0,
                        0,
                        snap.width,
                        snap.height,
                        screen,
                        snap.x,
                        snap.y,
                        SRCCOPY | CAPTUREBLT,
                    ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(snap)
            })();
            ReleaseDC(ptr::null_mut(), screen);
            result
        }
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        // SAFETY: The compatible DC and bitmap belong exclusively to this
        // sampler. Restore the borrowed stock bitmap before releasing ours.
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

struct State {
    image: Snapshot,
    cursor: Cell<POINT>,
    monitor: Cell<RECT>,
    pressed: Cell<bool>,
    outcome: Cell<Option<io::Result<Option<ColorValue>>>>,
}

/// Limit the loupe to the physical display containing the cursor. The virtual
/// desktop rectangle can include empty space beside a smaller second monitor.
fn loupe(cursor: POINT, monitor: RECT, origin: (i32, i32)) -> RECT {
    let axis = |value: i32, start: i32, end: i32| {
        if value + GAP + SIDE <= end {
            value + GAP
        } else {
            (value - GAP - SIDE).max(start)
        }
    };
    let left = axis(cursor.x, monitor.left, monitor.right) - origin.0;
    let top = axis(cursor.y, monitor.top, monitor.bottom) - origin.1;
    RECT {
        left,
        top,
        right: left + SIDE,
        bottom: top + SIDE,
    }
}

fn monitor_bounds(point: POINT) -> io::Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The monitor handle is borrowed and info is writable for cbSize.
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(io::Error::other(
                "Cannot locate the display under the cursor",
            ));
        }
    }
    Ok(info.rcMonitor)
}

impl State {
    fn lens(&self, p: POINT) -> RECT {
        loupe(p, self.monitor.get(), (self.image.x, self.image.y))
    }

    fn read(&self, cursor: POINT) -> io::Result<Option<ColorValue>> {
        // SAFETY: MonitorFromPoint excludes gaps between monitors. The bitmap
        // uses virtual desktop coordinates translated by its signed origin.
        unsafe {
            if MonitorFromPoint(cursor, MONITOR_DEFAULTTONULL).is_null() {
                return Ok(None);
            }
            let rgb = GetPixel(
                self.image.dc,
                cursor.x - self.image.x,
                cursor.y - self.image.y,
            );
            if rgb == CLR_INVALID {
                return Err(io::Error::other("Cannot read the selected desktop pixel"));
            }
            Ok(Some(ColorValue::from_rgb8(
                rgb as u8,
                (rgb >> 8) as u8,
                (rgb >> 16) as u8,
            )))
        }
    }

    fn paint(&self, hwnd: HWND) {
        // SAFETY: Called only for this overlay's WM_PAINT. Its paint region
        // clips both blits. Stock brushes are borrowed and never deleted.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let r = ps.rcPaint;
            BitBlt(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                self.image.dc,
                r.left,
                r.top,
                SRCCOPY,
            );
            let p = self.cursor.get();
            let lens = self.lens(p);
            let black = GetStockObject(BLACK_BRUSH);
            let white = GetStockObject(WHITE_BRUSH);
            FillRect(dc, &lens, black);
            // Clip the source explicitly at the outermost pixel so the
            // center still denotes the selected pixel along desktop edges.
            let x = p.x - self.image.x - CELLS / 2;
            let y = p.y - self.image.y - CELLS / 2;
            let sx = x.max(0);
            let sy = y.max(0);
            let w = (x + CELLS).min(self.image.width) - sx;
            let h = (y + CELLS).min(self.image.height) - sy;
            if w > 0 && h > 0 {
                StretchBlt(
                    dc,
                    lens.left + (sx - x) * ZOOM,
                    lens.top + (sy - y) * ZOOM,
                    w * ZOOM,
                    h * ZOOM,
                    self.image.dc,
                    sx,
                    sy,
                    w,
                    h,
                    SRCCOPY,
                );
            }
            FrameRect(dc, &lens, black);
            let x = lens.left + CELLS / 2 * ZOOM;
            let y = lens.top + CELLS / 2 * ZOOM;
            FrameRect(
                dc,
                &RECT {
                    left: x - 1,
                    top: y - 1,
                    right: x + ZOOM + 1,
                    bottom: y + ZOOM + 1,
                },
                black,
            );
            FrameRect(
                dc,
                &RECT {
                    left: x,
                    top: y,
                    right: x + ZOOM,
                    bottom: y + ZOOM,
                },
                white,
            );
            EndPaint(hwnd, &ps);
        }
    }
}

/// # Safety
/// Installed only on the sampling thread with a live State. The overlay is
/// destroyed before the stack-owned State leaves scope, including on errors.
unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: SetWindowSubclass installs this exact pointer. Only shared
    // references cross reentrant User32 calls; per-event state uses Cell.
    unsafe {
        let state = &*(data as *const State);
        let mut p = state.cursor.get();
        match msg {
            // The stock STATIC class can otherwise pass mouse clicks through
            // to a different window. Every pixel in the overlay is selectable.
            WM_NCHITTEST => {
                return HTCLIENT as LRESULT;
            }
            WM_PAINT => state.paint(hwnd),
            WM_ERASEBKGND => return 1,
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_CROSS));
                return 1;
            }
            WM_MOUSEMOVE => {
                if GetCursorPos(&mut p) != 0 {
                    let old = state.cursor.replace(p);
                    if old.x != p.x || old.y != p.y {
                        InvalidateRect(hwnd, &state.lens(old), 0);
                        let bounds = state.monitor.get();
                        if (p.x < bounds.left
                            || p.x >= bounds.right
                            || p.y < bounds.top
                            || p.y >= bounds.bottom)
                            && let Ok(bounds) = monitor_bounds(p)
                        {
                            state.monitor.set(bounds);
                        }
                        InvalidateRect(hwnd, &state.lens(p), 0);
                    }
                }
            }
            WM_KEYDOWN if matches!(w as u16, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                let (dx, dy) = match w as u16 {
                    VK_LEFT => (-1, 0),
                    VK_RIGHT => (1, 0),
                    VK_UP => (0, -1),
                    _ => (0, 1),
                };
                if GetCursorPos(&mut p) != 0 {
                    SetCursorPos(p.x + dx, p.y + dy);
                }
            }
            WM_KEYDOWN if w as u16 == VK_RETURN && l & (1 << 30) != 0 => {}
            WM_KEYDOWN if w as u16 != VK_ESCAPE && w as u16 != VK_RETURN => {
                return DefSubclassProc(hwnd, msg, w, l);
            }
            // Commit on release after a fresh press inside the sampler. This
            // consumes the entire gesture, including when it ends over another
            // application, and ignores the release that opened the sampler.
            WM_LBUTTONDOWN => state.pressed.set(true),
            WM_LBUTTONUP if !state.pressed.replace(false) => {}
            WM_KEYDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_CLOSE | WM_KILLFOCUS
            | WM_DISPLAYCHANGE => {
                let result = if msg == WM_LBUTTONUP || msg == WM_KEYDOWN && w as u16 == VK_RETURN {
                    if GetCursorPos(&mut p) == 0 {
                        Err(io::Error::last_os_error())
                    } else {
                        state.read(p)
                    }
                } else {
                    Ok(None)
                };
                state.outcome.set(Some(result));
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
            _ => return DefSubclassProc(hwnd, msg, w, l),
        }
        0
    }
}

fn sample(owner: HWND) -> io::Result<Option<ColorValue>> {
    let image = Snapshot::capture()?;
    // SAFETY: This UI thread owns the popup and pumps its messages. The STATIC
    // class is supplied by User32. DestroyWindow synchronously detaches the
    // subclass before its stack state or the backing bitmap can be dropped.
    unsafe {
        let mut point = POINT::default();
        if GetCursorPos(&mut point) == 0 {
            return Err(io::Error::last_os_error());
        }
        let state = State {
            image,
            cursor: Cell::new(point),
            monitor: Cell::new(monitor_bounds(point)?),
            pressed: Cell::new(false),
            outcome: Cell::new(None),
        };
        let image = &state.image;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            ptr::null(),
            WS_POPUP,
            image.x,
            image.y,
            image.width,
            image.height,
            owner,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            if SetWindowSubclass(
                hwnd,
                Some(procedure),
                SUBCLASS,
                (&state as *const State) as usize,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            if GetForegroundWindow() != hwnd {
                return Err(io::Error::other("Cannot activate the screen sampler"));
            }
            loop {
                if let Some(result) = state.outcome.take() {
                    return result;
                }
                let mut msg = MSG::default();
                match GetMessageW(&mut msg, ptr::null_mut(), 0, 0) {
                    -1 => return Err(io::Error::last_os_error()),
                    0 => {
                        PostQuitMessage(msg.wParam as i32);
                        return Ok(None);
                    }
                    _ => {
                        DispatchMessageW(&msg);
                    }
                }
            }
        })();
        DestroyWindow(hwnd);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loupe_stays_on_a_display_above_and_left_of_the_primary_monitor() {
        let monitor = RECT {
            left: -1280,
            top: -160,
            right: 0,
            bottom: 864,
        };
        for point in [POINT { x: -1, y: -160 }, POINT { x: -1280, y: 863 }] {
            let lens = loupe(point, monitor, (-1280, -160));
            assert!(lens.left >= 0 && lens.right <= 1280);
            assert!(lens.top >= 0 && lens.bottom <= 1024);
            assert_eq!(
                (lens.right - lens.left, lens.bottom - lens.top),
                (SIDE, SIDE)
            );
        }
    }
}
