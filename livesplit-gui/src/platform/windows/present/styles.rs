//! Native styles shared by GPU presentation and the software recovery path.
//!
//! This owns presentation-specific style guards and the native handle bridge,
//! not application window policy. Callers retain the UI-thread window while
//! applying styles; the guard removes its callback before releasing that owner.
use crate::GuiResult;
use std::{io, ptr, rc::Rc};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM},
    UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, LWA_ALPHA, STYLESTRUCT, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
        SetWindowLongPtrW, SetWindowPos, WM_NCACTIVATE, WM_NCDESTROY, WM_NCPAINT, WM_STYLECHANGING,
        WS_BORDER, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
    },
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub(crate) fn window_hwnd(window: &dyn Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

pub(super) fn set_gpu_composition_style(window: &dyn Window) -> GuiResult<()> {
    let hwnd = window_hwnd(window).ok_or_else(|| io::Error::other("window has no HWND"))?;
    // DirectComposition provides alpha without layered-window hit testing.
    // GPU HWNDs are created with NOREDIRECTIONBITMAP; retain it when winit
    // changes unrelated native flags and never mix this with a layered bitmap.
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = (old & !(WS_EX_LAYERED as isize)) | WS_EX_NOREDIRECTIONBITMAP as isize;
        if next != old {
            SetLastError(0);
            if SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) == 0 && GetLastError() != 0 {
                return Err(io::Error::last_os_error().into());
            }
            if SetWindowPos(
                hwnd,
                ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
        }
    }
    Ok(())
}

// Winit rebuilds GWL_STYLE/GWL_EXSTYLE from cached flags even for unrelated
// changes such as Always on top. Its borderless top-level windows still carry
// WS_CAPTION (hidden through WM_NCCALCSIZE), and its cache does not know about
// our layered DIB surface. Repairing those bits on the next render is too late:
// removing WS_EX_LAYERED loses the surface, and the native caption can flash.
// Filter the proposed bits *before* Windows applies them, leaving unrelated
// flags (visibility, activation, resize, topmost, etc.) under winit's control.
const BORDERLESS: usize = 1;
const LAYERED: usize = 2;
const SOFTWARE_STYLE_SUBCLASS: usize = 1;

pub(super) struct SoftwareWindowStyle {
    // The window remains alive until the callback has been removed. Both this
    // guard and all HWND operations stay on the UI thread (Rc is not Send).
    window: Rc<dyn Window>,
    installed: bool,
}

impl SoftwareWindowStyle {
    pub(super) fn new(window: Rc<dyn Window>, transparent: bool) -> GuiResult<Self> {
        let hwnd =
            window_hwnd(window.as_ref()).ok_or_else(|| io::Error::other("window has no HWND"))?;
        let old_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        let old_ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        let recovery = old_ex_style & WS_EX_NOREDIRECTIONBITMAP != 0;
        let flags = if transparent || !window.is_decorated() {
            BORDERLESS
        } else {
            0
        } | if transparent || recovery { LAYERED } else { 0 };
        let mut guard = Self {
            window,
            installed: false,
        };
        if flags != 0 {
            // The callback stores only immutable policy bits, not a pointer to
            // this movable Rust object. No borrowed state crosses the Win32 ABI.
            if unsafe {
                SetWindowSubclass(
                    hwnd,
                    Some(software_style_proc),
                    SOFTWARE_STYLE_SUBCLASS,
                    flags,
                )
            } == 0
            {
                return Err(
                    io::Error::other("SetWindowSubclass for software presentation failed").into(),
                );
            }
            guard.installed = true;
        }
        let style = software_style(GWL_STYLE, old_style, flags);
        let ex_style = software_style(GWL_EXSTYLE, old_ex_style, flags);
        for (index, old, new) in [
            (GWL_STYLE, old_style, style),
            (GWL_EXSTYLE, old_ex_style, ex_style),
        ] {
            if new != old {
                unsafe {
                    SetLastError(0);
                }
                if unsafe { SetWindowLongPtrW(hwnd, index, new as isize) } == 0
                    && unsafe { GetLastError() } != 0
                {
                    return Err(io::Error::last_os_error().into());
                }
            }
        }
        if (style != old_style || ex_style != old_ex_style)
            && unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        // A GPU-created HWND cannot remove NOREDIRECTIONBITMAP. Give opaque
        // fallback windows system-managed layered redirection once; preserving
        // LAYERED afterwards also preserves this constant-alpha configuration.
        // Per-pixel-alpha windows instead supply their bitmap with ULW_ALPHA.
        if recovery
            && !transparent
            && unsafe { SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        Ok(guard)
    }
}

fn software_style(index: i32, style: u32, flags: usize) -> u32 {
    match index {
        GWL_STYLE if flags & BORDERLESS != 0 => (style & !(WS_CAPTION | WS_BORDER)) | WS_POPUP,
        GWL_EXSTYLE if flags & LAYERED != 0 => style | WS_EX_LAYERED,
        _ => style,
    }
}

unsafe extern "system" fn software_style_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    flags: usize,
) -> LRESULT {
    // Forward to the existing window procedure, then enforce only our renderer
    // invariants. WM_STYLECHANGING supplies a writable STYLESTRUCT for the
    // duration of the synchronous call; modifying it never exposes an interim
    // caption or removes the layered surface. Do not render or reenter Rust UI
    // state here: winit may be updating its own window state during this call.
    if flags & BORDERLESS != 0 {
        match message {
            // Even with WS_CAPTION removed, DefWindowProc can paint a classic
            // caption over the GDI client bitmap during activation/deactivation.
            // A borderless Skia surface owns the entire window, so native frame
            // painting is never appropriate. Still forward activation to winit
            // for its focus bookkeeping: the documented lParam=-1 suppresses
            // only DefWindowProc's non-client repaint.
            WM_NCPAINT => return 0,
            WM_NCACTIVATE => return unsafe { DefSubclassProc(hwnd, message, wparam, -1) },
            _ => {}
        }
    }
    if message == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(hwnd, Some(software_style_proc), subclass_id);
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_STYLECHANGING {
        if let Some(styles) = unsafe { (lparam as *mut STYLESTRUCT).as_mut() } {
            styles.styleNew = software_style(wparam as i32, styles.styleNew, flags);
        }
        return 0;
    }
    result
}

impl Drop for SoftwareWindowStyle {
    fn drop(&mut self) {
        if self.installed
            && let Some(hwnd) = window_hwnd(self.window.as_ref())
        {
            unsafe {
                RemoveWindowSubclass(hwnd, Some(software_style_proc), SOFTWARE_STYLE_SUBCLASS);
            }
        }
    }
}
