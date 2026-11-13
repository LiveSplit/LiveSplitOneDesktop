//! Cached application-icon decoding for window icons and other RGBA consumers.
//!
//! Owns decoding from the Windows resource or embedded PNG, not window creation
//! or presentation. The immutable cache retains decoded pixels for the process;
//! callers borrow them without owning native resources. Windows GDI objects stay
//! local to the decoding call and are released after pixel conversion.

use std::sync::OnceLock;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "windows"))]
mod portable;
#[cfg(target_os = "windows")]
mod windows;

// One arm applies on every target (the first whose predicate holds), so
// adding a platform cannot select two backends or none.
cfg_select! {
    target_os = "windows" => {
        use windows::load_decoded_rgba;
    }
    target_os = "linux" => {
        use linux::load_decoded_rgba;
    }
    target_os = "macos" => {
        use macos::load_decoded_rgba;
    }
    _ => {
        use portable::load_decoded_rgba;
    }
}

/// Returns the application icon decoded as RGBA pixels.
///
/// On Windows this is decoded from the embedded `.ico` resource (ID 1), so no
/// PNG bytes are embedded in that target. On non-Windows platforms it decodes
/// the PNG rasterized from `src/icon.svg` by the build script.
pub fn decoded_rgba() -> Option<&'static (Vec<u8>, u32, u32)> {
    static RGBA: OnceLock<Option<(Vec<u8>, u32, u32)>> = OnceLock::new();
    RGBA.get_or_init(load_decoded_rgba).as_ref()
}
