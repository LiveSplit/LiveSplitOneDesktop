//! Borrowed Win32 window identity below native presentation and popup policy.
//!
//! This module only observes raw handle variants; it owns no native resources,
//! styles or application state. It compiles on every host because some popup
//! requests historically observe handles even outside Windows. Callers keep the
//! window valid on its UI thread; copying a token does not retain its owner or
//! establish parent lifetime safety during bulk teardown.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::num::NonZeroIsize;

/// Borrowed native identity with no ownership or lifetime extension.
///
/// The popup manager copies this token freely when it resolves popup owners.
/// Its value stays private to the platform tree so nothing else can interpret
/// it as an OS handle or manufacture one independently of a window observation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowHandle {
    // Portable request paths preserve the observed bits and copy the token into
    // child requests, but deliberately never interpret it. Only the Windows
    // backend needs raw access; the underscore marks that intentional retention.
    _hwnd: NonZeroIsize,
}

impl WindowHandle {
    /// A stand-in token for tests of ownership policy. It must never reach a
    /// native API: it identifies no window.
    #[cfg(test)]
    pub(crate) fn for_test(raw: NonZeroIsize) -> Self {
        Self { _hwnd: raw }
    }
}

#[cfg(target_os = "windows")]
impl WindowHandle {
    pub(crate) fn as_raw(self) -> isize {
        self._hwnd.get()
    }
}

/// Observe once; unavailable and non-Win32 handles preserve their absent result.
///
/// This intentionally queries on every host. Callers whose old platform policy
/// skipped observation use the selected popup backend instead, keeping that skip.
pub(crate) fn borrowed_window_handle(
    window: &(impl HasWindowHandle + ?Sized),
) -> Option<WindowHandle> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };

    Some(WindowHandle { _hwnd: handle.hwnd })
}
