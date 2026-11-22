//! Translation between winit's window identifiers and the GUI's.
//!
//! winit's identifiers pass through unchanged as raw values, so the same
//! window always maps to the same [`WindowId`]. This module owns nothing else;
//! the window itself is `platform::winit::native_window`.

use crate::WindowId;
use winit::window as native;

/// Translate winit's identifier.
pub(crate) fn window_id(id: native::WindowId) -> WindowId {
    WindowId::from_raw(id.into_raw())
}

/// The inverse of [`window_id`], for desktop tests that deliver winit's events
/// to windows the runner names by the GUI's identifier.
#[cfg(test)]
pub(crate) fn native_window_id(id: WindowId) -> native::WindowId {
    native::WindowId::from_raw(id.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_keep_winit_identity() {
        let native = native::WindowId::from_raw(0x5eed);

        assert_eq!(window_id(native), WindowId::from_raw(0x5eed));
        assert_eq!(native_window_id(window_id(native)), native);
        assert_ne!(
            window_id(native),
            window_id(native::WindowId::from_raw(0x5eee))
        );
    }
}
