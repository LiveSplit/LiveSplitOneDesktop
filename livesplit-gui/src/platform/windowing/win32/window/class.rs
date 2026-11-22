//! Registration of the backend's window classes.
//!
//! A window class names the window procedure Windows calls for every window
//! created with it. This module owns only registration; the procedures live
//! with the windows they serve (`procedure`, `wake`).
//!
//! Classes are registered for the whole process and never unregistered.
//! Several event loops can run in one process (desktop tests run one per
//! thread), and unregistering a class while another loop's windows use it
//! fails, so each loop registers on startup, accepts a class that already
//! exists, and leaves the classes to process exit. They hold no Rust state:
//! every window carries its own state in its user data.

use crate::GuiResult;
use std::{io, mem, ptr};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{CS_HREDRAW, CS_VREDRAW, RegisterClassExW, WNDCLASSEXW, WNDPROC},
    },
    core::PCWSTR,
};

/// This executable's module, which owns the window classes and the windows
/// created with them.
pub(crate) fn instance() -> HINSTANCE {
    // SAFETY: A null name returns the executable's own module handle, which
    // stays valid for the life of the process and needs no release.
    unsafe { GetModuleHandleW(ptr::null()) }
}

/// Register the class `name` (a NUL-terminated wide string with static
/// lifetime) with `procedure`, unless it is already registered.
///
/// The class has no background brush, icon or cursor: content paints every
/// pixel, the window sets its icon itself and the procedure answers
/// `WM_SETCURSOR`. Without a background brush, `WM_ERASEBKGND` paints nothing,
/// so resizing never flashes a background color.
pub(crate) fn register(name: PCWSTR, procedure: WNDPROC) -> GuiResult<()> {
    let class = WNDCLASSEXW {
        cbSize: mem::size_of::<WNDCLASSEXW>() as u32,
        // Redraw the whole window when either dimension changes, since the
        // content's layout depends on the size.
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: procedure,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance(),
        hIcon: ptr::null_mut(),
        hCursor: ptr::null_mut(),
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: name,
        hIconSm: ptr::null_mut(),
    };

    // SAFETY: `class` is fully initialized and `name` is a static
    // NUL-terminated string, so the class name outlives the registration.
    if unsafe { RegisterClassExW(&class) } == 0 {
        // SAFETY: Reads this thread's error from the failed call above.
        let error = unsafe { GetLastError() };

        if error != ERROR_CLASS_ALREADY_EXISTS {
            return Err(io::Error::from_raw_os_error(error as i32).into());
        }
    }

    Ok(())
}
