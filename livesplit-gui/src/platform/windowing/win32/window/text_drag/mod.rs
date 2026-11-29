//! Win32 Unicode text transfers. Each window registers a drop target and
//! owns its outgoing payload. OLE pumps messages, so start tracking only
//! after widget dispatch returns, with no widget or window-state borrow held.

mod target;
pub(crate) use target::Registration;

use crate::{
    GuiResult, TextDragImage, TextDragOrigin, TextDragSource, diagnostics,
    platform::windowing::win32::window::{NativeWindow, WindowData},
};
use dpi::LogicalSize;
use std::{char, io, mem, ptr, rc::Rc};
use windows::Win32::{
    Foundation::{COLORREF, POINT, SIZE},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
        HBITMAP, HGDIOBJ,
    },
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject,
            STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
        },
        DataExchange::RegisterClipboardFormatW,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock},
        Ole::{
            CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_MOVE, OleInitialize, OleUninitialize,
            ReleaseStgMedium,
        },
    },
    UI::Shell::{
        CFSTR_PREFERREDDROPEFFECT, CLSID_DragDropHelper, IDragSourceHelper, SHCreateDataObject,
        SHDRAGIMAGE, SHDoDragDrop,
    },
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND},
    System::Memory::GlobalUnlock,
    UI::{
        HiDpi::GetSystemMetricsForDpi,
        Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, VK_LBUTTON},
        WindowsAndMessaging::{
            PostMessageW, SM_CXDRAG, SM_CYDRAG, USER_DEFAULT_SCREEN_DPI, WM_APP,
        },
    },
};

// Private to the framework's native window class; no pointer crosses the queue.
pub(crate) const START: u32 = WM_APP + 1;

pub(crate) struct Payload {
    source: Source,
    image: Option<TextDragImage>,
}

enum Source {
    Copy(String),
    Editable(Rc<TextDragOrigin>),
}

impl TextDragSource for NativeWindow {
    fn threshold(&self) -> LogicalSize<f32> {
        // SAFETY: Read the live source window's per-monitor system settings.
        unsafe {
            let dpi = self.dpi();
            let logical = USER_DEFAULT_SCREEN_DPI as f32 / dpi as f32;
            LogicalSize::new(
                GetSystemMetricsForDpi(SM_CXDRAG, dpi).max(1) as f32 * logical,
                GetSystemMetricsForDpi(SM_CYDRAG, dpi).max(1) as f32 * logical,
            )
        }
    }

    fn image_scale(&self) -> f64 {
        self.data().scale_factor.get()
    }

    fn start(&self, text: String, image: Option<TextDragImage>) {
        self.queue_text_drag(Payload {
            source: Source::Copy(text),
            image,
        });
    }

    fn start_editable(&self, origin: Rc<TextDragOrigin>, image: Option<TextDragImage>) {
        self.queue_text_drag(Payload {
            source: Source::Editable(origin),
            image,
        });
    }
}

impl NativeWindow {
    fn queue_text_drag(&self, payload: Payload) {
        self.data().text_drag.set(Some(payload));
        // SAFETY: A private message to our own live window, with no borrowed data.
        if unsafe { PostMessageW(self.hwnd(), START, 0, 0) } == 0 {
            self.data().text_drag.take();
            diagnostics::report(format_args!(
                "Cannot schedule text drag: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

struct Ole;

impl Ole {
    fn enter() -> windows::core::Result<Self> {
        // SAFETY: Initialize OLE on this STA for the duration of tracking.
        unsafe { OleInitialize(None) }?;
        Ok(Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: Balances this thread's successful OleInitialize.
        unsafe { OleUninitialize() };
    }
}

pub(crate) fn run(hwnd: HWND, window: &WindowData, payload: Payload) -> GuiResult<()> {
    // A release or capture transfer may have overtaken the posted request.
    // Never start tracking a button another window now owns.
    // SAFETY: Query and release only this thread's capture for the live source.
    unsafe {
        if GetKeyState(i32::from(VK_LBUTTON)) >= 0 || GetCapture() != hwnd {
            return Ok(());
        }
        if ReleaseCapture() == 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    let _ole = Ole::enter()?;
    let (text, effects) = match &payload.source {
        Source::Copy(text) => (text.as_str(), DROPEFFECT_COPY),
        Source::Editable(origin) => (origin.text(), DROPEFFECT_COPY | DROPEFFECT_MOVE),
    };
    let data = unicode_data(text)?;
    if let Some(image) = payload.image
        && let Err(error) = attach_image(&data, &image)
    {
        diagnostics::report(format_args!("Cannot show text drag preview: {error}"));
    }
    if let Source::Editable(origin) = &payload.source {
        *window.drag_origin.borrow_mut() = Some((data.clone(), origin.clone()));
    }
    // SAFETY: The Shell supplies the drop source and handles Escape/release.
    // The data object and the originating HWND state outlive the modal loop.
    let result = unsafe { SHDoDragDrop(None, &data, None, effects) };
    window.drag_origin.borrow_mut().take();
    result?;
    Ok(())
}

fn unicode_data(text: &str) -> GuiResult<IDataObject> {
    // CF_UNICODETEXT uses CRLF and a trailing UTF-16 NUL. Replace embedded
    // NULs rather than letting a target see only a prefix of the selection.
    let mut units = Vec::with_capacity(text.len().saturating_add(1));
    let mut previous = 0;
    const CR: u16 = b'\r' as u16;
    const LF: u16 = b'\n' as u16;
    for unit in text.encode_utf16() {
        if unit == LF && previous != CR {
            units.push(CR);
        }
        units.push(if unit == 0 {
            char::REPLACEMENT_CHARACTER as u16
        } else {
            unit
        });
        previous = unit;
    }
    units.push(0);
    // SAFETY: Shell creates an empty data object that also accepts the
    // private formats used by its cross-process drag-image helper.
    let data: IDataObject = unsafe { SHCreateDataObject(None, None, None) }?;
    set_bytes(&data, &text_format(), bytemuck::cast_slice(&units))?;
    // OLE has one allowed-effects mask for the whole gesture. Tell Shell
    // targets that a text export prefers copy; the source window itself
    // recognizes this data object and can move between its own fields.
    // SAFETY: The Shell provides this NUL-terminated clipboard format name.
    let preferred = unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) };
    if preferred == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let format = FORMATETC {
        cfFormat: u16::try_from(preferred)?,
        ..text_format()
    };
    set_bytes(&data, &format, &DROPEFFECT_COPY.0.to_ne_bytes())?;
    Ok(data)
}

fn set_bytes(data: &IDataObject, format: &FORMATETC, bytes: &[u8]) -> GuiResult<()> {
    // SAFETY: The movable allocation is exclusively ours until SetData
    // succeeds. ReleaseStgMedium frees it on every error path.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let mut medium = STGMEDIUM {
            tymed: format.tymed,
            u: STGMEDIUM_0 { hGlobal: handle },
            ..Default::default()
        };
        let dst = GlobalLock(handle).cast::<u8>();
        if dst.is_null() {
            let error = io::Error::last_os_error();
            ReleaseStgMedium(&mut medium);
            return Err(error.into());
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        if GlobalUnlock(handle.0) == 0 && GetLastError() != 0 {
            let error = io::Error::last_os_error();
            ReleaseStgMedium(&mut medium);
            return Err(error.into());
        }
        if let Err(err) = data.SetData(format, &medium, true) {
            ReleaseStgMedium(&mut medium);
            return Err(err.into());
        }
    }
    Ok(())
}

fn text_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_UNICODETEXT.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

fn attach_image(data: &IDataObject, image: &TextDragImage) -> windows::core::Result<()> {
    let size = image.size();
    let offset = image.hotspot();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.width,
            biHeight: -size.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: The top-down 32-bit DIB has exactly the validated BGRA image's
    // size. The helper premultiplies its straight alpha. No color key should
    // erase a real glyph color.
    unsafe {
        let helper: IDragSourceHelper =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        let mut bits = ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        ptr::copy_nonoverlapping(image.pixels().as_ptr(), bits.cast(), image.pixels().len());
        hand_off_bitmap(bitmap, |bitmap| {
            helper.InitializeFromBitmap(
                &SHDRAGIMAGE {
                    sizeDragImage: SIZE {
                        cx: size.width,
                        cy: size.height,
                    },
                    ptOffset: POINT {
                        x: offset.x,
                        y: offset.y,
                    },
                    hbmpDragImage: bitmap,
                    crColorKey: COLORREF(u32::MAX),
                },
                data,
            )
        })
    }
}

/// Give a freshly created bitmap to the Shell's drag-image helper.
/// `InitializeFromBitmap` takes ownership only when it succeeds; after a
/// rejection the bitmap still belongs to us. The text drag itself goes on
/// without a preview, so without this every rejected drag would leak one
/// GDI object, against a default per-process quota of 10,000.
fn hand_off_bitmap(
    bitmap: HBITMAP,
    initialize: impl FnOnce(HBITMAP) -> windows::core::Result<()>,
) -> windows::core::Result<()> {
    let result = initialize(bitmap);

    // SAFETY: The helper rejected the bitmap, so nothing else references it.
    if result.is_err() && !unsafe { DeleteObject(HGDIOBJ(bitmap.0)) }.as_bool() {
        // DeleteObject sets no extended error information.
        diagnostics::report(format_args!("Cannot release a rejected text drag preview"));
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::E_FAIL,
        Graphics::Gdi::{BITMAP, GetObjectW},
    };

    /// GetObjectType keeps reporting a deleted handle's type from the
    /// user-mode handle table; GetObjectW fails once the object is gone.
    fn bitmap_exists(object: HGDIOBJ) -> bool {
        let mut bitmap = BITMAP::default();
        // SAFETY: The output buffer is a writable BITMAP of the stated size,
        // and querying a released handle only fails.
        unsafe {
            GetObjectW(
                object,
                mem::size_of::<BITMAP>() as i32,
                Some((&raw mut bitmap).cast()),
            ) != 0
        }
    }

    #[test]
    fn a_rejected_drag_image_releases_its_bitmap() {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 1,
                biHeight: -1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = ptr::null_mut();
        // SAFETY: A 1x1 DIB section owned by this test, with valid out pointers.
        let bitmap =
            unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.unwrap();
        let object = HGDIOBJ(bitmap.0);
        assert!(bitmap_exists(object));

        assert!(hand_off_bitmap(bitmap, |_| Err(E_FAIL.into())).is_err());

        assert!(!bitmap_exists(object));
    }

    #[test]
    fn ole_text_has_windows_line_endings_and_survives_embedded_nuls() {
        let _ole = Ole::enter().unwrap();
        let data = unicode_data("one\r\ntwo\n🎨\0end").unwrap();
        let actual = target::read_text(&data).unwrap();
        assert_eq!(actual, "one\r\ntwo\r\n🎨�end");
    }
}
