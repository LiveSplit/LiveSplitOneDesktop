//! Isolated native GDI allocation/release checks for the real WindowBitmap.
//!
//! The process-wide counter requires one exact ignored test per process, with
//! allocation, flushing and measurement on this thread. This observes resource
//! recovery, not individual handle identity or the order of GDI deletion calls.

use crate::platform::os::windows::present::bitmap::*;
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, GetLastError, SetLastError},
    System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources},
};

// Small nonzero DIBs exercise the real bitmap/DC owners with bounded memory
// (24 * 16 * 4 bytes per bitmap). Eight simultaneous owners make growth visible.
const BITMAP_WIDTH: usize = 24;
const BITMAP_HEIGHT: usize = 16;
const LIVE_BITMAPS: usize = 8;

fn gdi_objects() -> GuiResult<u32> {
    // SAFETY: The current-process pseudo handle supports this query and must
    // not be closed. Clear/read last error immediately around the count query
    // because zero can mean either no GDI objects or an actionable API failure.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let count = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);

        if count == 0 {
            let error = GetLastError();

            if error != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(error as i32).into());
            }
        }

        Ok(count)
    }
}

fn flush_gdi() -> GuiResult<()> {
    // SAFETY: Flush this test thread's completed GDI operations before counting
    // resources. No borrowed bitmap pixels or native draw operation is active.
    if unsafe { GdiFlush() } == 0 {
        return Err(io::Error::other("test GdiFlush failed").into());
    }

    Ok(())
}

#[test]
#[ignore = "requires Windows GDI/desktop; run this exact test alone in its process"]
fn bitmap_drop_returns_gdi_objects_to_baseline() -> GuiResult<()> {
    // Warm lazy GDI initialization before taking the process baseline.
    drop(WindowBitmap::new(BITMAP_WIDTH, BITMAP_HEIGHT)?);
    flush_gdi()?;
    let baseline = gdi_objects()?;
    let bitmaps = (0..LIVE_BITMAPS)
        .map(|_| WindowBitmap::new(BITMAP_WIDTH, BITMAP_HEIGHT))
        .collect::<GuiResult<Vec<_>>>()?;
    flush_gdi()?;
    let live = gdi_objects()?;
    assert!(live > baseline, "live bitmaps/DCs must increase GDI usage");
    drop(bitmaps);
    flush_gdi()?;
    let released = gdi_objects()?;
    eprintln!(
        "[native-teardown] GDI objects: baseline={baseline}, live={live}, released={released}"
    );

    assert_eq!(
        released, baseline,
        "bitmap/DC destruction leaked GDI objects"
    );

    Ok(())
}
