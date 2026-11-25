//! Settings availability for the existing Windows application backend.
//!
//! Acceleration is implemented here, so its preference is offered regardless of
//! current device availability. Rendering retains device discovery and fallback.

use crate::platform::capabilities::Relaunch;
use std::{env, io, process::Command, ptr};
use windows_sys::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::w,
};

pub const HARDWARE_ACCELERATION_RELAUNCH: Option<Relaunch> = Some(relaunch);

fn relaunch(failure_message: &str) -> io::Result<()> {
    // Startup restores the persisted splits and layout. Replaying the original
    // invocation could instead reopen a document the user has since replaced.
    env::current_exe()
        .and_then(|exe| Command::new(exe).spawn())
        .map(drop)
        .inspect_err(|error| {
            let message: Vec<u16> = format!("{failure_message}\n\n{error}")
                .encode_utf16()
                .chain([0])
                .collect();

            // SAFETY: No application window survives shutdown. Both strings
            // are NUL-terminated and live until the synchronous dialog returns.
            unsafe {
                MessageBoxW(
                    ptr::null_mut(),
                    message.as_ptr(),
                    w!("LiveSplit One"),
                    MB_OK | MB_ICONERROR,
                );
            }
        })
}

/// Borderless timer edges use the windowing backend's native resize drag.
pub fn supports_drag_resize_window() -> bool {
    true
}
