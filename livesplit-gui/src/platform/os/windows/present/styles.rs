//! Native styles shared by GPU presentation and the software recovery path.
//!
//! This owns presentation-specific style guards and uses the shared handle bridge,
//! not application window policy. Callers retain the UI-thread window while
//! applying styles; the guard removes its callback before releasing that owner.
use crate::{
    GuiResult,
    platform::{
        backend::NativeWindow, os::windows::handle::window_hwnd, windowing::NativeWindowOps,
    },
};
use std::{io, ptr};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, LPARAM, LRESULT, SetLastError, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, LWA_ALPHA, STYLESTRUCT, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
            SetWindowLongPtrW, SetWindowPos, WM_NCACTIVATE, WM_NCDESTROY, WM_NCPAINT,
            WM_STYLECHANGING, WS_BORDER, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
            WS_POPUP,
        },
    },
};

pub(crate) fn set_gpu_composition_style(window: &NativeWindow) -> GuiResult<()> {
    let hwnd = window_hwnd(window).ok_or_else(|| io::Error::other("window has no HWND"))?;
    // DirectComposition provides alpha without layered-window hit testing.
    // GPU HWNDs are created with NOREDIRECTIONBITMAP; retain it when the
    // windowing backend changes unrelated native flags and never mix this with
    // a layered bitmap.
    //
    // SAFETY: `window` keeps `hwnd` alive for the whole block, and these calls
    // run on the UI thread that owns it. They only read and write the window's
    // style words and ask Windows to recompute its frame; no memory is shared.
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

// Native style changes must preserve the presenter's borderless layered DIB
// contract. Repairing incompatible bits on the next render is too late:
// removing WS_EX_LAYERED loses the surface, and the native caption can flash.
// Filter the proposed bits *before* Windows applies them, leaving unrelated
// flags (visibility, activation, resize, topmost, etc.) under the backend's control.
const BORDERLESS: usize = 1;
const LAYERED: usize = 2;
const SOFTWARE_STYLE_SUBCLASS: usize = 1;

pub(crate) struct SoftwareWindowStyle {
    // The window remains alive until the callback has been removed. Both this
    // guard and all HWND operations stay on the UI thread (Rc is not Send).
    window: NativeWindow,
    installed: bool,
}

impl SoftwareWindowStyle {
    pub(crate) fn new(window: NativeWindow, transparent: bool) -> GuiResult<Self> {
        let hwnd = window_hwnd(&window).ok_or_else(|| io::Error::other("window has no HWND"))?;
        // SAFETY: `window` keeps `hwnd` alive, and reading a style word of a
        // live window of this thread has no other requirement.
        let old_style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        // SAFETY: As above.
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
            //
            // SAFETY: `hwnd` is alive and owned by this thread, as the subclass
            // API requires. `software_style_proc` is a `'static` function, and
            // the guard removes it in `Drop` (or the procedure removes itself
            // at WM_NCDESTROY), so it is never called for a reused handle.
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
                // SAFETY: Clearing this thread's last-error value has no
                // preconditions. It lets a zero return below, which is also a
                // valid previous style, be told apart from a failure.
                unsafe {
                    SetLastError(0);
                }

                // SAFETY: `hwnd` is a live window of this thread, and only one
                // of its style words is replaced. Reading the last error has no
                // preconditions.
                if unsafe { SetWindowLongPtrW(hwnd, index, new as isize) } == 0
                    && unsafe { GetLastError() } != 0
                {
                    return Err(io::Error::last_os_error().into());
                }
            }
        }

        // SAFETY: `hwnd` is a live window of this thread. With these flags the
        // call neither moves, sizes, reorders nor activates it; it only makes
        // Windows apply the changed styles to the frame.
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
        //
        // SAFETY: `hwnd` is a live window of this thread that has just been
        // given WS_EX_LAYERED, which this call requires.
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

/// The subclass procedure that enforces a software-presented window's style
/// flags: it keeps the window borderless if `BORDERLESS` is set and layered
/// if `LAYERED` is set. The flags are independent; a decorated window can be
/// layered and keep its caption.
///
/// # Safety
///
/// Only Windows may call this, as the subclass procedure installed by
/// [`SoftwareWindowStyle::new`], with the arguments of a message sent to the
/// live window `hwnd` on its own thread.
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
    // state here: the backend's window procedure may be updating its own window
    // state during this call.
    if flags & BORDERLESS != 0 {
        match message {
            // Even with WS_CAPTION removed, DefWindowProc can paint a classic
            // caption over the GDI client bitmap during activation/deactivation.
            // A borderless Skia surface owns the entire window, so native frame
            // painting is never appropriate. Still forward activation down the
            // procedure chain so the default activation result is kept; the
            // backend tracks focus on WM_SETFOCUS and WM_KILLFOCUS, not here.
            // The documented lParam=-1 suppresses only DefWindowProc's
            // non-client repaint.
            WM_NCPAINT => return 0,
            // SAFETY: Forwards the message this subclass procedure is
            // handling, as Windows requires of it; only lParam changes, to its
            // documented value.
            WM_NCACTIVATE => return unsafe { DefSubclassProc(hwnd, message, wparam, -1) },
            _ => {}
        }
    }

    if message == WM_NCDESTROY {
        // SAFETY: Removing this procedure from its own window while it handles
        // that window's last message is how Windows expects a subclass to
        // detach; the message is still forwarded below.
        unsafe {
            RemoveWindowSubclass(hwnd, Some(software_style_proc), subclass_id);
        }
    }

    // SAFETY: Forwards the unmodified message this procedure was called with.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };

    if message == WM_STYLECHANGING {
        // SAFETY: WM_STYLECHANGING is sent, not posted, and its contract makes
        // lParam point to a writable STYLESTRUCT that stays valid until the
        // window procedure returns. Windows supplies one from SetWindowLong; a
        // sender on this thread must provide the same.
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
            && let Some(hwnd) = window_hwnd(&self.window)
        {
            // SAFETY: `self.window` still keeps `hwnd` alive, and this runs on
            // its UI thread. Removing a subclass that the procedure already
            // removed at WM_NCDESTROY only fails, harmlessly.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(software_style_proc), SOFTWARE_STYLE_SUBCLASS);
            }
        }
    }
}
