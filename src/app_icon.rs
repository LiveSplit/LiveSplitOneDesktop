//! Cached application-icon decoding for window attributes and other RGBA consumers.
//!
//! Owns decoding from the Windows resource or embedded PNG, not window creation
//! or presentation. The immutable cache retains decoded pixels for the process;
//! callers borrow them without owning native resources. Windows GDI objects stay
//! local to the decoding call and are released after pixel conversion.

use std::sync::OnceLock;

#[cfg(not(target_os = "windows"))]
use image::ImageFormat;

#[cfg(target_os = "windows")]
use std::ptr;

#[cfg(target_os = "windows")]
use windows_sys::Win32::{
    Graphics::Gdi::{
        BI_BITFIELDS, BITMAPINFO, BITMAPV5HEADER, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        DI_NORMAL, DestroyIcon, DrawIconEx, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
    },
};

/// Returns the application icon decoded as RGBA pixels.
///
/// On Windows this is decoded from the embedded `.ico` resource (ID 1), so no
/// PNG bytes are embedded in that target. On non-Windows platforms it decodes
/// the PNG rasterized from `src/icon.svg` by the build script.
pub fn decoded_rgba() -> Option<&'static (Vec<u8>, u32, u32)> {
    static RGBA: OnceLock<Option<(Vec<u8>, u32, u32)>> = OnceLock::new();
    RGBA.get_or_init(load_decoded_rgba).as_ref()
}

#[cfg(not(target_os = "windows"))]
fn load_decoded_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let image =
        image::load_from_memory_with_format(include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png")), ImageFormat::Png).ok()?;
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some((rgba.into_raw(), width, height))
}

#[cfg(target_os = "windows")]
fn load_decoded_rgba() -> Option<(Vec<u8>, u32, u32)> {
    load_icon_rgba_from_resource(1, 256)
}

#[cfg(target_os = "windows")]
fn load_icon_rgba_from_resource(resource_id: u16, size: i32) -> Option<(Vec<u8>, u32, u32)> {
    if size <= 0 {
        return None;
    }

    // SAFETY: Native resources are acquired and used on this thread, with null
    // results checked before use. A successful 32-bit DIB allocation provides
    // size * size * 4 writable bytes, and its bitmap stays alive through the
    // conversion. The selected object is restored before final resource teardown.
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        if module.is_null() {
            return None;
        }

        let icon = LoadImageW(
            module,
            resource_id as usize as *const u16,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) as HICON;
        if icon.is_null() {
            return None;
        }

        let screen_dc = GetDC(ptr::null_mut());
        if screen_dc.is_null() {
            DestroyIcon(icon);
            return None;
        }

        let memory_dc = CreateCompatibleDC(screen_dc);
        if memory_dc.is_null() {
            ReleaseDC(ptr::null_mut(), screen_dc);
            DestroyIcon(icon);
            return None;
        }

        let mut info = BITMAPV5HEADER {
            bV5Size: std::mem::size_of::<BITMAPV5HEADER>() as u32,
            bV5Width: size,
            // Negative height requests a top-down DIB so row order matches UI coordinates.
            bV5Height: -size,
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
        let dib = CreateDIBSection(
            screen_dc,
            (&raw mut info).cast::<BITMAPINFO>(),
            DIB_RGB_COLORS,
            &mut pixels,
            ptr::null_mut(),
            0,
        );

        ReleaseDC(ptr::null_mut(), screen_dc);

        if dib.is_null() || pixels.is_null() {
            DeleteDC(memory_dc);
            DestroyIcon(icon);
            return None;
        }

        let previous_object = SelectObject(memory_dc, dib as HGDIOBJ);
        if previous_object.is_null() {
            DeleteObject(dib as HGDIOBJ);
            DeleteDC(memory_dc);
            DestroyIcon(icon);
            return None;
        }

        let pixel_count = (size as usize) * (size as usize);
        let bgra = std::slice::from_raw_parts_mut(pixels.cast::<u8>(), pixel_count * 4);
        bgra.fill(0);

        let draw_ok = DrawIconEx(
            memory_dc,
            0,
            0,
            icon,
            size,
            size,
            0,
            ptr::null_mut(),
            DI_NORMAL,
        );

        let rgba = if draw_ok != 0 {
            // DIB memory is BGRA; convert to RGBA for downstream consumers.
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for chunk in bgra.as_chunks::<4>().0 {
                rgba.extend_from_slice(&[chunk[2], chunk[1], chunk[0], chunk[3]]);
            }
            Some((rgba, size as u32, size as u32))
        } else {
            None
        };

        SelectObject(memory_dc, previous_object);
        DeleteObject(dib as HGDIOBJ);
        DeleteDC(memory_dc);
        DestroyIcon(icon);

        rgba
    }
}
