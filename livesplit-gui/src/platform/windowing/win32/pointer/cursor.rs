//! The system cursors the GUI's cursor icons map to.
//!
//! This module owns only the mapping and the loading of shared system
//! cursors; which cursor a window shows, and when, belongs to the window
//! procedure (`WM_SETCURSOR`) and the window's cursor state.
//!
//! The mapping is ported from winit's Windows backend (`to_windows_cursor` in
//! `winit-win32/src/util.rs` at revision 10a1fdb of
//! https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), which is licensed under the
//! Apache License, Version 2.0. Changes: it maps the GUI's cursor icons
//! rather than winit's, and loading the cursor moved into this module.
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

use crate::interaction::events::CursorIcon;
use std::ptr;
use windows_sys::{
    Win32::UI::WindowsAndMessaging::{
        HCURSOR, IDC_APPSTARTING, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_HELP, IDC_IBEAM, IDC_NO,
        IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IDC_WAIT, LoadCursorW,
    },
    core::PCWSTR,
};

/// The system cursor shown for `icon`, which is shared and never destroyed.
/// Null when the system cannot load it, which `SetCursor` treats as hiding
/// the cursor; that cannot happen for the predefined cursors used here.
pub(crate) fn system_cursor(icon: CursorIcon) -> HCURSOR {
    // SAFETY: A null instance with a predefined `IDC_*` identifier loads a
    // shared system cursor; the identifier is an integer resource, not a
    // pointer that must stay valid.
    unsafe { LoadCursorW(ptr::null_mut(), cursor_resource(icon)) }
}

/// The predefined cursor resource for `icon`. Windows has no equivalent for
/// some icons; those fall back to the closest match or the arrow, as winit's
/// Windows backend does, so both backends show the same cursors.
fn cursor_resource(icon: CursorIcon) -> PCWSTR {
    match icon {
        CursorIcon::Default => IDC_ARROW,
        CursorIcon::Pointer => IDC_HAND,
        CursorIcon::Crosshair => IDC_CROSS,
        CursorIcon::Text | CursorIcon::VerticalText => IDC_IBEAM,
        CursorIcon::NotAllowed | CursorIcon::NoDrop => IDC_NO,
        CursorIcon::Grab | CursorIcon::Grabbing | CursorIcon::Move | CursorIcon::AllScroll => {
            IDC_SIZEALL
        }
        CursorIcon::EResize
        | CursorIcon::WResize
        | CursorIcon::EwResize
        | CursorIcon::ColResize => IDC_SIZEWE,
        CursorIcon::NResize
        | CursorIcon::SResize
        | CursorIcon::NsResize
        | CursorIcon::RowResize => IDC_SIZENS,
        CursorIcon::NeResize | CursorIcon::SwResize | CursorIcon::NeswResize => IDC_SIZENESW,
        CursorIcon::NwResize | CursorIcon::SeResize | CursorIcon::NwseResize => IDC_SIZENWSE,
        CursorIcon::Wait => IDC_WAIT,
        CursorIcon::Progress => IDC_APPSTARTING,
        CursorIcon::Help => IDC_HELP,
        _ => IDC_ARROW,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_cursors_follow_their_axis() {
        assert_eq!(cursor_resource(CursorIcon::EwResize), IDC_SIZEWE);
        assert_eq!(cursor_resource(CursorIcon::ColResize), IDC_SIZEWE);
        assert_eq!(cursor_resource(CursorIcon::NsResize), IDC_SIZENS);
        assert_eq!(cursor_resource(CursorIcon::NwseResize), IDC_SIZENWSE);
        assert_eq!(cursor_resource(CursorIcon::NeswResize), IDC_SIZENESW);
    }

    #[test]
    fn icons_without_a_system_cursor_fall_back_to_the_arrow() {
        assert_eq!(cursor_resource(CursorIcon::Default), IDC_ARROW);
        assert_eq!(cursor_resource(CursorIcon::ZoomIn), IDC_ARROW);
        assert_eq!(cursor_resource(CursorIcon::Cell), IDC_ARROW);
    }
}
