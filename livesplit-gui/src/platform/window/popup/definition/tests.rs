//! Window-free input-order checks for the production popup definition seam.
//!
//! Synthetic raw handles are variant tokens only. No parent attachment, window,
//! display, GPU, global content state or native focus is exercised by these tests.
//! Runtime tests independently assert placement/output values.

use crate::{
    graphics::{Point, Rect},
    platform::window::popup::{definition::*, x11_popup_role},
};
use std::{
    cell::{Cell, RefCell},
    ffi,
    num::NonZeroU32,
    ptr::NonNull,
};
use winit::raw_window_handle::{
    AppKitWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
};

// Distinct coordinate spaces make each callback's purpose explicit. Their values
// are intentionally unrelated to runtime sizing, which runtime tests cover.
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

/// The parents winit popups have: winit creates no windows on Windows, where
/// the Win32 backend places its popups itself.
fn parents() -> [(Option<RawWindowHandle>, Input, bool); 5] {
    // These safe constructors do not borrow a native resource. The arbitrary XID
    // only distinguishes the Xlib variant; it is never passed to a native API.
    const XLIB_TOKEN: ffi::c_ulong = 1;
    [
        (
            Some(RawWindowHandle::Wayland(WaylandWindowHandle::new(
                NonNull::<u8>::dangling().cast(),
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
            Input::LogicalPosition,
            false,
        ),
        (None, Input::PhysicalPosition, false),
    ]
}

#[test]
fn content_queries_follow_selected_backend_order() {
    // This is the expected native role capability, independent of the production
    // selector, using synthetic handles without native window creation.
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
                PopupAnchor::Point(Point::new(
                    LOGICAL_POSITION.x as f32,
                    LOGICAL_POSITION.y as f32,
                ))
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

#[test]
fn submenus_flip_beside_their_parent_menu_where_the_positioner_flips() {
    let appkit = Some(RawWindowHandle::AppKit(AppKitWindowHandle::new(
        NonNull::<u8>::dangling().cast(),
    )));
    let wayland = Some(RawWindowHandle::Wayland(WaylandWindowHandle::new(
        NonNull::<u8>::dangling().cast(),
    )));
    let attributes = |parent, anchor| {
        popup_definition_attributes(
            parent,
            || false,
            || SURFACE_SIZE,
            || anchor,
            || PHYSICAL_POSITION,
            || PopupRole::PopupMenu,
        )
        .positioner
        .expect("anchored popups have a positioner")
    };

    // A point anchor opens at the point, as before.
    let point = attributes(
        appkit,
        PopupAnchor::Point(Point::new(
            LOGICAL_POSITION.x as f32,
            LOGICAL_POSITION.y as f32,
        )),
    );
    assert_eq!(point.anchor, WindowAnchor::TopLeft);
    assert_eq!(
        point.anchor_rect,
        (LOGICAL_POSITION.into(), LogicalSize::new(1.0, 1.0).into())
    );

    // Flipping uses both dimensions of the menu row.
    let row = Rect::from_xywh(
        LOGICAL_POSITION.x as f32,
        LOGICAL_POSITION.y as f32,
        100.0,
        32.0,
    );
    let after = attributes(appkit, PopupAnchor::Beside(row));
    assert_eq!(after.anchor, WindowAnchor::TopRight);
    assert_eq!(
        after.anchor_rect,
        (
            LOGICAL_POSITION.into(),
            LogicalSize::new(100.0, 32.0).into()
        )
    );
    assert_eq!(after.gravity, WindowGravity::BottomRight);
    assert!(
        after
            .constraint_adjustment
            .contains(WindowConstraintAdjustment::FLIP_X)
    );

    // Wayland must fit long, scrollable menus through the compositor too.
    let wayland = attributes(wayland, PopupAnchor::Beside(row));
    assert_eq!(wayland.anchor, after.anchor);
    assert_eq!(wayland.anchor_rect, after.anchor_rect);
    assert_eq!(wayland.constraint_adjustment, after.constraint_adjustment);
}
