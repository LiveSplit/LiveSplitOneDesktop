//! Native software bitmaps shared by opaque and per-pixel-alpha windows.
//!
//! Presenters choose when to draw/present; this module owns GDI bitmap/DC cleanup.
//! Callers keep all access on the UI thread and finish exclusive pixel borrows
//! before presentation or dropping the bitmap storage.
use crate::{
    GuiResult,
    platform::{backend::NativeWindow, os::windows::present::window_hwnd},
};
use std::{error::Error, io, mem, ptr, slice};
use windows_sys::Win32::{
    Foundation::{POINT, RECT, SIZE},
    Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, BLENDFUNCTION, BitBlt,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
        GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject, ValidateRect,
    },
    UI::WindowsAndMessaging::{GetWindowRect, ULW_ALPHA, UpdateLayeredWindow},
};

#[cfg(test)]
mod tests;

pub(crate) struct WindowBitmap {
    dc: HDC,
    bitmap: HBITMAP,
    previous_object: HGDIOBJ,
    pixels: *mut u32,
    width: usize,
    height: usize,
}

impl WindowBitmap {
    pub(crate) fn new(width: usize, height: usize) -> GuiResult<Self> {
        let bi_width = i32::try_from(width)
            .map_err(|_| io::Error::other(format!("bitmap width is out of range: {width}")))?;
        let bi_height = i32::try_from(height)
            .map_err(|_| io::Error::other(format!("bitmap height is out of range: {height}")))?;

        // SAFETY: Getting the screen's DC has no preconditions. Every path
        // below releases it with the matching ReleaseDC(NULL, ..).
        let screen_dc = unsafe { GetDC(ptr::null_mut()) };

        if screen_dc.is_null() {
            return Err(win32_error("GetDC(NULL) for software bitmap"));
        }

        // SAFETY: `screen_dc` is the valid DC obtained above. The memory DC
        // is owned by the returned bitmap, which deletes it in `Drop`.
        let dc = unsafe { CreateCompatibleDC(screen_dc) };

        if dc.is_null() {
            // SAFETY: Releases the screen DC obtained above, once.
            unsafe {
                ReleaseDC(ptr::null_mut(), screen_dc);
            }

            return Err(win32_error("CreateCompatibleDC for software bitmap"));
        }

        let mut info = BITMAPV5HEADER {
            bV5Size: mem::size_of::<BITMAPV5HEADER>() as u32,
            bV5Width: bi_width,
            bV5Height: -bi_height,
            bV5Planes: 1,
            bV5BitCount: 32,
            bV5Compression: BI_BITFIELDS,
            bV5RedMask: 0x00ff0000,
            bV5GreenMask: 0x0000ff00,
            bV5BlueMask: 0x000000ff,
            bV5AlphaMask: 0xff000000,
            ..Default::default()
        };

        let mut pixels = ptr::null_mut();

        // SAFETY: `info` is a complete BITMAPV5HEADER, which GDI accepts in
        // place of a BITMAPINFO because its first field gives its size; with
        // BI_BITFIELDS the masks are part of the header. `pixels` receives the
        // section's memory, which GDI owns until the bitmap is deleted.
        let bitmap = unsafe {
            CreateDIBSection(
                screen_dc,
                (&raw mut info).cast::<BITMAPINFO>(),
                DIB_RGB_COLORS,
                &mut pixels,
                ptr::null_mut(),
                0,
            )
        };

        // SAFETY: Releases the screen DC obtained above, once; the section
        // does not depend on it.
        unsafe {
            ReleaseDC(ptr::null_mut(), screen_dc);
        }

        if bitmap.is_null() || pixels.is_null() {
            // SAFETY: Deletes the memory DC created above, which nothing else
            // refers to yet.
            unsafe {
                DeleteDC(dc);
            }

            return Err(win32_error(&format!(
                "CreateDIBSection for software bitmap ({width}x{height})"
            )));
        }

        // SAFETY: Both handles were created above and are valid. The bitmap
        // stays selected until `Drop` restores `previous_object`.
        let previous_object = unsafe { SelectObject(dc, bitmap as HGDIOBJ) };

        if previous_object.is_null() {
            // SAFETY: Deletes the section and DC created above; neither is
            // selected into or used by anything else.
            unsafe {
                DeleteObject(bitmap as HGDIOBJ);
                DeleteDC(dc);
            }

            return Err(win32_error("SelectObject for software bitmap"));
        }

        Ok(Self {
            dc,
            bitmap,
            previous_object,
            pixels: pixels.cast(),
            width,
            height,
        })
    }

    pub(crate) fn present_opaque(&self, window: &NativeWindow) -> GuiResult<()> {
        let hwnd = window_hwnd(window).ok_or_else(|| io::Error::other("window has no HWND"))?;

        // SAFETY: `window` keeps `hwnd` alive, and this runs on its UI thread.
        // The window DC is released on every path after it is obtained. The
        // copy reads at most this bitmap's own extent from its memory DC, and
        // GdiFlush finishes that read before the pixels can be borrowed again.
        unsafe {
            let target = GetDC(hwnd);

            if target.is_null() {
                return Err(win32_error("GetDC for opaque bitmap"));
            }

            // SRCCOPY uses RGB and ignores the source alpha byte. Skia can leave
            // that byte intact, avoiding softbuffer's full-frame clearing pass.
            let copied = BitBlt(
                target,
                0,
                0,
                self.width as i32,
                self.height as i32,
                self.dc,
                0,
                0,
                SRCCOPY,
            );

            // GDI may batch the read from our DIB. Finish it before Skia can
            // overwrite the allocation for the next frame. This is memory
            // synchronization, not a display/VSync wait.
            let flushed = GdiFlush();
            let error = if copied == 0 || flushed == 0 {
                Some(win32_error("BitBlt/GdiFlush for opaque bitmap"))
            } else {
                None
            };

            ReleaseDC(hwnd, target);

            if let Some(error) = error {
                return Err(error);
            }

            ValidateRect(hwnd, ptr::null());
        }

        Ok(())
    }

    pub(crate) fn pixels_mut(&mut self) -> &mut [u32] {
        // SAFETY: the top-down 32-bit DIB owns width * height initialized pixels.
        // The mutable borrow excludes drawing/presentation until the renderer releases
        // its borrowed surface; Drop frees the bitmap only after that borrow.
        unsafe { slice::from_raw_parts_mut(self.pixels, self.width * self.height) }
    }

    /// Snapshot this bitmap's extent of the composed desktop, in BGRA order.
    /// One copy keeps all test samples on the same frame. Reading screen
    /// pixels individually can wait a refresh per pixel and starve the
    /// window's message loop long enough for Windows to ghost the fixture.
    #[cfg(test)]
    #[track_caller]
    pub(crate) fn capture_desktop(&mut self, x: i32, y: i32) -> &[u32] {
        use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::CAPTUREBLT};

        // SAFETY: This UI-thread DIB has the stated dimensions and is not
        // borrowed during the copy. Include layered windows in the capture
        // and finish the GDI write before borrowing its pixels.
        unsafe {
            assert!(DwmFlush() >= 0);
            let screen = GetDC(ptr::null_mut());
            assert!(!screen.is_null());
            let copied = BitBlt(
                self.dc,
                0,
                0,
                self.width as i32,
                self.height as i32,
                screen,
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            );
            let flushed = GdiFlush();
            ReleaseDC(ptr::null_mut(), screen);
            assert_ne!(copied, 0, "could not capture the composed popup");
            assert_ne!(flushed, 0, "could not finish the screen copy");
        }

        self.pixels_mut()
    }
}

impl Drop for WindowBitmap {
    fn drop(&mut self) {
        // SAFETY: `new` created both handles and selected the bitmap into the
        // DC. Restoring the DC's original object first deselects the bitmap,
        // which GDI requires before deleting it. No pixel borrow can outlive
        // `self`, so nothing reads the section's memory afterwards.
        unsafe {
            SelectObject(self.dc, self.previous_object);
            DeleteObject(self.bitmap as HGDIOBJ);
            DeleteDC(self.dc);
        }
    }
}

pub(crate) fn present_layered_window(
    window: &NativeWindow,
    layered_buffer: &WindowBitmap,
    width: usize,
    height: usize,
) -> GuiResult<()> {
    let Some(hwnd) = window_hwnd(window) else {
        return Ok(());
    };

    let size = SIZE {
        cx: width.try_into().map_err(|_| {
            io::Error::other(format!(
                "layered window update width is out of range: {width}"
            ))
        })?,
        cy: height.try_into().map_err(|_| {
            io::Error::other(format!(
                "layered window update height is out of range: {height}"
            ))
        })?,
    };

    let source = POINT { x: 0, y: 0 };

    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };

    let mut rect = RECT::default();
    // SAFETY: `window` keeps `hwnd` alive, and `rect` is a writable RECT.
    let got_rect = unsafe { GetWindowRect(hwnd, &raw mut rect) };

    if got_rect == 0 {
        return Err(win32_error(&format!(
            "GetWindowRect for layered window ({width}x{height}, hwnd={hwnd:p})"
        )));
    }

    let destination = POINT {
        x: rect.left,
        y: rect.top,
    };

    // SAFETY: Getting the screen's DC has no preconditions; it is released
    // below on every path.
    let screen_dc = unsafe { GetDC(ptr::null_mut()) };

    if screen_dc.is_null() {
        return Err(win32_error("GetDC(NULL) for UpdateLayeredWindow"));
    }

    // SAFETY: `hwnd` is a live layered window of this thread, both DCs are
    // valid, and every pointer refers to a local that outlives the call.
    // GDI reads the source only through `layered_buffer.dc`, which knows the
    // extent of the bitmap selected into it, never through its raw pixels.
    let success = unsafe {
        UpdateLayeredWindow(
            hwnd,
            screen_dc,
            &destination,
            &size,
            layered_buffer.dc,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        )
    };

    // SAFETY: Releases the screen DC obtained above, once.
    unsafe {
        ReleaseDC(ptr::null_mut(), screen_dc);
    }

    if success == 0 {
        Err(win32_error(&format!(
            "UpdateLayeredWindow ({width}x{height}, hwnd={hwnd:p}, hdc_src={:p})",
            layered_buffer.dc,
        )))
    } else {
        Ok(())
    }
}

fn win32_error(context: &str) -> Box<dyn Error> {
    io::Error::other(format!("{context}: {}", io::Error::last_os_error())).into()
}
