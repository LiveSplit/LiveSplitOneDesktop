//! Window-free input-order checks for the production popup definition seam.
//!
//! Synthetic raw handles are variant tokens only. No parent attachment, window,
//! display, GPU, global content state or native focus is exercised by these tests.
//! Existing runtime characterizations independently assert placement/output values.

use std::{
    cell::{Cell, RefCell},
    num::{NonZeroIsize, NonZeroU32},
    ptr::NonNull,
};

use winit::raw_window_handle::{
    AppKitWindowHandle, WaylandWindowHandle, Win32WindowHandle, XcbWindowHandle, XlibWindowHandle,
};

use super::*;
use crate::platform::popup::x11_popup_role;

// Distinct coordinate spaces make each callback's purpose explicit. Their values
// are intentionally unrelated to runtime sizing, which existing tests characterize.
const LOGICAL_POSITION: LogicalPosition<f64> = LogicalPosition::new(17.25, 29.5);
const PHYSICAL_POSITION: PhysicalPosition<i32> = PhysicalPosition::new(-200, 350);
const SURFACE_SIZE: LogicalSize<f64> = LogicalSize::new(80.0, 40.0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Input {
    Focus,
    Size,
    LogicalPosition,
    PhysicalPosition,
    Role,
}

fn parents() -> [(Option<RawWindowHandle>, Input, bool); 6] {
    // These safe constructors do not borrow a native resource. The arbitrary XID
    // only distinguishes the Xlib variant; it is never passed to a native API.
    const XLIB_TOKEN: std::ffi::c_ulong = 1;
    [
        (
            Some(RawWindowHandle::Wayland(WaylandWindowHandle::new(
                NonNull::<u8>::dangling().cast(),
            ))),
            Input::LogicalPosition,
            false,
        ),
        (
            Some(RawWindowHandle::Win32(Win32WindowHandle::new(
                NonZeroIsize::MIN,
            ))),
            Input::LogicalPosition,
            false,
        ),
        (
            Some(RawWindowHandle::Xlib(XlibWindowHandle::new(XLIB_TOKEN))),
            Input::PhysicalPosition,
            true,
        ),
        (
            Some(RawWindowHandle::Xcb(XcbWindowHandle::new(NonZeroU32::MIN))),
            Input::PhysicalPosition,
            true,
        ),
        (
            Some(RawWindowHandle::AppKit(AppKitWindowHandle::new(
                NonNull::<u8>::dangling().cast(),
            ))),
            Input::PhysicalPosition,
            false,
        ),
        (None, Input::PhysicalPosition, false),
    ]
}

#[test]
fn content_queries_follow_selected_backend_order() {
    // This is the expected native role capability, independent of the production
    // selector. Windows still exercises synthetic Wayland/X11 geometry variants.
    const NATIVE_X11_ROLES: bool = cfg!(all(
        unix,
        not(any(
            target_vendor = "apple",
            target_os = "android",
            target_os = "emscripten",
            target_os = "redox"
        ))
    ));
    for (parent, position_input, x11_parent) in parents() {
        let inputs = RefCell::new(Vec::new());
        let attributes = popup_definition_attributes(
            parent,
            || {
                inputs.borrow_mut().push(Input::Focus);
                true
            },
            || {
                inputs.borrow_mut().push(Input::Size);
                SURFACE_SIZE
            },
            || {
                inputs.borrow_mut().push(Input::LogicalPosition);
                LOGICAL_POSITION
            },
            || {
                inputs.borrow_mut().push(Input::PhysicalPosition);
                PHYSICAL_POSITION
            },
            || {
                inputs.borrow_mut().push(Input::Role);
                PopupRole::Combo
            },
        );
        let mut expected = vec![Input::Focus, Input::Size, position_input];
        if NATIVE_X11_ROLES && x11_parent {
            expected.push(Input::Role);
        }
        assert_eq!(inputs.into_inner(), expected, "{parent:?}");
        assert!(attributes.parent_window().is_none(), "{parent:?}");
    }
}

#[test]
fn x11_role_query_is_lazy_for_non_x11_parents() {
    for (parent, _, x11_parent) in parents() {
        let queries = Cell::new(0);
        let role = x11_popup_role(
            || {
                queries.set(queries.get() + 1);
                PopupRole::Tooltip
            },
            parent,
        );
        assert_eq!(role, x11_parent.then_some(PopupRole::Tooltip), "{parent:?}");
        assert_eq!(queries.get(), usize::from(x11_parent), "{parent:?}");
    }
}
