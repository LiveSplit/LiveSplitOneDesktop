//! Window-free ordinary-window alpha capability and observation-laziness checks.
//!
//! Display variants are inert classification tokens, never borrowed or sent to a
//! native API. These tests observe the production facade without a desktop/GPU;
//! they do not certify native visuals, compositor alpha or presenter output.

use std::{cell::Cell, ffi, ptr::NonNull};

use winit::raw_window_handle::{
    AppKitDisplayHandle, HandleError, RawDisplayHandle, WaylandDisplayHandle, WindowsDisplayHandle,
    XcbDisplayHandle, XlibDisplayHandle,
};

use crate::platform::window::preserve_window_alpha;

#[test]
fn disabled_alpha_skips_display_observation() {
    assert!(!preserve_window_alpha(false, || {
        panic!("an opaque window must not query display capabilities")
    }));
}

#[test]
fn requested_alpha_observes_once_and_preserves_protocol_policy() {
    // Screen zero is only a constructor fixture, not a queried native display.
    const PRIMARY_SCREEN: ffi::c_int = 0;
    let cases = [
        (
            Ok(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                NonNull::<u8>::dangling().cast(),
            ))),
            true,
        ),
        (
            Ok(RawDisplayHandle::Xlib(XlibDisplayHandle::new(
                None,
                PRIMARY_SCREEN,
            ))),
            true,
        ),
        (
            Ok(RawDisplayHandle::Xcb(XcbDisplayHandle::new(
                None,
                PRIMARY_SCREEN,
            ))),
            true,
        ),
        (
            Ok(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
            false,
        ),
        (
            Ok(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
            false,
        ),
        (Err(HandleError::NotSupported), false),
        (Err(HandleError::Unavailable), false),
    ];

    for (case, (display, expected)) in cases.into_iter().enumerate() {
        let queries = Cell::new(0);
        let preserved = preserve_window_alpha(true, || {
            queries.set(queries.get() + 1);
            display
        });
        assert_eq!(preserved, expected, "display case {case}");
        assert_eq!(queries.get(), 1, "display case {case}");
    }
}
