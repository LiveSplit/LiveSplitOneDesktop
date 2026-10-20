//! Shared Windows window-handle lookup below presentation and window policy.
//!
//! Borrows a handle without retaining or mutating the window. Callers keep the
//! window valid on its UI thread while using the result; missing/non-Win32 handles
//! remain absent. This module owns no styles, native resources or application state.

use windows_sys::Win32::Foundation::HWND;
use winit::window::Window;

use crate::platform::win32::borrowed_window_handle;

pub(crate) fn window_hwnd(window: &dyn Window) -> Option<HWND> {
    borrowed_window_handle(window).map(|handle| handle.as_raw() as HWND)
}
