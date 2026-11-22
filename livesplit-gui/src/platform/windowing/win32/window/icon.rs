//! Window icons: the title bar image of the backend's windows.
//!
//! This follows winit's Windows backend exactly, because its icons proved
//! reliable everywhere Windows shows them. A window's icon is loaded once, at
//! Windows' default icon size, and set as the window's small icon only. The
//! taskbar and Alt+Tab then show the executable's own icon, which is the same
//! image at every size Windows asks for. The icon is never replaced, and
//! [`Icon`] destroys it only after its window is gone.
//!
//! A version that also set the big icon and reloaded it at each DPI once
//! left the taskbar button without an icon (not reproducible since). Keep
//! this module aligned with winit unless a change is verified on the desktop.
//!
//! This module does not decide which icon a window has; the window
//! definition does.
//!
//! Loading is ported from winit's Windows backend (`winit-win32/src/icon.rs`
//! at revision 10a1fdb of https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), which is licensed under the
//! Apache License, Version 2.0. Changes: it loads the GUI's icon sources,
//! reports failures instead of returning winit's error type, and builds a
//! proper 1-bit mask for RGBA icons (see `transparency_mask`).
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

use crate::{
    diagnostics,
    host::window::{IconSource, WindowIcon},
    platform::windowing::win32::window::class,
};
use std::{io, ptr};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            CreateIcon, DestroyIcon, HICON, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LoadImageW,
            SendMessageW, WM_SETICON,
        },
    },
    core::PCWSTR,
};

/// Bytes per pixel of RGBA icons and of the 32-bit color bitmap `CreateIcon`
/// receives.
const BYTES_PER_PIXEL: usize = 4;

/// An icon handle a window shows, destroyed on drop. The window's state holds
/// it, which the window releases only after it is destroyed.
pub(crate) struct Icon(HICON);

impl Icon {
    /// Load `icon`. Failures are reported and leave the window with the
    /// default icon.
    pub(crate) fn load(icon: &WindowIcon) -> Option<Self> {
        let loaded = match icon.source() {
            IconSource::Resource(ordinal) => load_resource(*ordinal),
            IconSource::Rgba {
                rgba,
                width,
                height,
            } => from_rgba(rgba, *width, *height),
        };

        loaded
            .map(Self)
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "[window] Cannot load the window icon: {error}"
                ));
            })
            .ok()
    }

    /// The handle, for tests that check when it is destroyed.
    #[cfg(test)]
    pub(crate) fn raw(&self) -> HICON {
        self.0
    }

    /// Show this icon in `hwnd`'s title bar, as its small icon.
    pub(crate) fn show(&self, hwnd: HWND) {
        // SAFETY: WM_SETICON only stores the handle, which this icon keeps
        // alive until after the window is destroyed. The result is the
        // window's previous small icon, which a new window does not have.
        unsafe { SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, self.0 as LPARAM) };
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: The icon was created or loaded (without LR_SHARED) by
        // `load`, so it is owned, and its window is destroyed.
        if unsafe { DestroyIcon(self.0) } == 0 {
            diagnostics::report(format_args!(
                "[window] Cannot destroy a window icon: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

/// The executable's icon resource with `ordinal`, at the default icon size.
fn load_resource(ordinal: u16) -> io::Result<HICON> {
    // SAFETY: Loads the executable's icon resource by ordinal (an integer
    // resource, not a pointer). A zero size with LR_DEFAULTSIZE selects the
    // system's default icon size, as winit loads it. Without LR_SHARED the
    // icon is owned and must be destroyed, which `Icon` does.
    let icon = unsafe {
        LoadImageW(
            class::instance(),
            usize::from(ordinal) as PCWSTR,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE,
        )
    };

    if icon.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(icon as HICON)
    }
}

/// An icon from straight RGBA rows: a 32-bit color bitmap, whose alpha
/// decides transparency, and the 1-bit mask older drawing paths use.
fn from_rgba(rgba: &[u8], width: u32, height: u32) -> io::Result<HICON> {
    let mask = transparency_mask(rgba, width as usize, height as usize);
    let bgra = bgra(rgba);

    // SAFETY: `bgra` holds `width * height` 32-bit pixels (the window icon
    // checked the dimensions) and `mask` is a full 1-bit mask with
    // word-aligned rows, as CreateIcon reads them. The result is owned.
    let icon = unsafe {
        CreateIcon(
            ptr::null_mut(),
            width as i32,
            height as i32,
            1,
            (BYTES_PER_PIXEL * 8) as u8,
            mask.as_ptr(),
            bgra.as_ptr(),
        )
    };

    if icon.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(icon)
    }
}

/// The color bitmap `CreateIcon` takes: BGRA instead of RGBA.
fn bgra(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<BYTES_PER_PIXEL>()
        .0
        .iter()
        .flat_map(|&[red, green, blue, alpha]| [blue, green, red, alpha])
        .collect()
}

/// The icon's AND mask: one bit per pixel, set where the pixel is fully
/// transparent, rows padded to 16-bit words as Windows bitmaps require.
///
/// winit passed one byte per pixel instead, which is not the format
/// `CreateIcon` reads; Windows mostly ignores the mask for 32-bit icons with
/// alpha, but a byte-per-pixel buffer is shorter than a proper mask for
/// icons narrower than 16 pixels.
fn transparency_mask(rgba: &[u8], width: usize, height: usize) -> Vec<u8> {
    const WORD_BITS: usize = 16;
    let stride = width.div_ceil(WORD_BITS) * 2;
    let mut mask = vec![0u8; stride * height];

    for (index, [.., alpha]) in rgba.as_chunks::<BYTES_PER_PIXEL>().0.iter().enumerate() {
        if *alpha == 0 {
            let (row, column) = (index / width, index % width);
            mask[row * stride + column / 8] |= 0x80 >> (column % 8);
        }
    }

    mask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_pixels_become_bgra() {
        assert_eq!(
            bgra(&[1, 2, 3, 255, 4, 5, 6, 0]),
            [3, 2, 1, 255, 6, 5, 4, 0]
        );
    }

    #[test]
    fn the_mask_marks_transparent_pixels_in_word_aligned_rows() {
        // Two rows of two pixels: transparent, opaque / opaque, transparent.
        let rgba = [0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 0];
        assert_eq!(
            transparency_mask(&rgba, 2, 2),
            [0b1000_0000, 0, 0b0100_0000, 0]
        );

        // A 17-pixel row needs two words.
        assert_eq!(transparency_mask(&[255; 17 * 4], 17, 1).len(), 4);
    }
}
