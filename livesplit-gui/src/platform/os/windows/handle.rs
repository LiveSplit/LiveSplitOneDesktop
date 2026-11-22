//! Shared Windows window-handle lookup below presentation and window policy.
//!
//! Borrows a handle without retaining or mutating the window. Callers keep the
//! window valid on its UI thread while using the result; missing/non-Win32 handles
//! remain absent. This module owns no styles, native resources or application state.

use crate::platform::windowing::win32::borrowed_window_handle;
use raw_window_handle::HasWindowHandle;
use windows_sys::Win32::Foundation::HWND;

/// Any backend's window, or a raw handle owner such as a test's own window.
pub(crate) fn window_hwnd(window: &(impl HasWindowHandle + ?Sized)) -> Option<HWND> {
    borrowed_window_handle(window).map(|handle| handle.as_raw() as HWND)
}
