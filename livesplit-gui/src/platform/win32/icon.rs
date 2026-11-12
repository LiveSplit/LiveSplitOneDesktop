//! Window icons: the title bar and taskbar images of the backend's windows.
//!
//! [`WindowIcons`] owns the icon handles shown by one window and destroys them
//! when replaced or when the window's state is dropped (after the window is
//! destroyed, so it never shows a destroyed icon). Resource icons are loaded at
//! the sizes Windows uses for the window's DPI and reloaded when it changes;
//! RGBA icons are converted once and scaled by Windows. This module does not
//! decide which icon a window has; the window definition does.

use crate::{
    diagnostics,
    platform::win32::class,
    window::{IconSource, WindowIcon},
};
use std::{io, ptr};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::{
            HiDpi::GetSystemMetricsForDpi,
            WindowsAndMessaging::{
                CreateIcon, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LoadImageW,
                SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
            },
        },
    },
    core::PCWSTR,
};

/// Bytes per pixel of RGBA icons and of the 32-bit color bitmap `CreateIcon`
/// receives.
const BYTES_PER_PIXEL: usize = 4;

/// The icon handles a window shows, destroyed on drop. `small` is None when
/// one handle serves both sizes.
pub(crate) struct WindowIcons {
    big: HICON,
    small: Option<HICON>,
}

impl WindowIcons {
    /// Load `icon` at the sizes of `dpi`. Failures are reported and leave
    /// the window with the default icon.
    pub(crate) fn load(icon: &WindowIcon, dpi: u32) -> Option<Self> {
        let loaded = match icon.source() {
            IconSource::Resource(ordinal) => load_resource(*ordinal, dpi),
            IconSource::Rgba {
                rgba,
                width,
                height,
            } => from_rgba(rgba, *width, *height).map(|big| Self { big, small: None }),
        };

        loaded
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "[window] Cannot load the window icon: {error}"
                ));
            })
            .ok()
    }

    /// Show these icons in `hwnd`'s title bar and taskbar button.
    pub(crate) fn show(&self, hwnd: HWND) {
        // SAFETY: WM_SETICON only stores the handles, which these icons keep
        // alive until they are replaced or the window is destroyed. The
        // results are the previous handles, which their owner destroys.
        unsafe {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, self.big as LPARAM);
            SendMessageW(
                hwnd,
                WM_SETICON,
                ICON_SMALL as usize,
                self.small.unwrap_or(self.big) as LPARAM,
            );
        }
    }

    /// Whether these icons should be reloaded when the DPI changes: only
    /// resource icons come in several sizes.
    pub(crate) fn follows_dpi(icon: &WindowIcon) -> bool {
        matches!(icon.source(), IconSource::Resource(_))
    }
}

impl Drop for WindowIcons {
    fn drop(&mut self) {
        for icon in [Some(self.big), self.small].into_iter().flatten() {
            // SAFETY: Icons created by `load` are owned (not shared) and no
            // longer shown: they were replaced or their window is destroyed.
            if unsafe { DestroyIcon(icon) } == 0 {
                diagnostics::report(format_args!(
                    "[window] Cannot destroy a window icon: {}",
                    io::Error::last_os_error()
                ));
            }
        }
    }
}

fn load_resource(ordinal: u16, dpi: u32) -> io::Result<WindowIcons> {
    let load = |width, height| {
        // SAFETY: Reads system metrics for the given DPI, then loads the
        // executable's icon resource by ordinal (an integer resource, not a
        // pointer) at that size. Without LR_SHARED the icon is owned and must
        // be destroyed, which `WindowIcons` does.
        let icon = unsafe {
            LoadImageW(
                class::instance(),
                usize::from(ordinal) as PCWSTR,
                IMAGE_ICON,
                GetSystemMetricsForDpi(width, dpi),
                GetSystemMetricsForDpi(height, dpi),
                0,
            )
        };

        if icon.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(icon as HICON)
        }
    };

    let big = load(SM_CXICON, SM_CYICON)?;

    match load(SM_CXSMICON, SM_CYSMICON) {
        Ok(small) => Ok(WindowIcons {
            big,
            small: Some(small),
        }),
        Err(error) => {
            // Do not leak the big icon when the small one fails.
            drop(WindowIcons { big, small: None });
            Err(error)
        }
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

    #[test]
    fn only_resource_icons_follow_the_dpi() {
        assert!(WindowIcons::follows_dpi(&WindowIcon::from_resource(1)));
        assert!(!WindowIcons::follows_dpi(
            &WindowIcon::from_rgba(vec![0; 4], 1, 1).unwrap()
        ));
    }
}
