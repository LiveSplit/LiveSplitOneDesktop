//! One OLE drop target per live HWND. The Shell draws the drag image and the
//! GUI hit-tests the current position. File names are read once on entry, text
//! and file contents only on release, outside any widget or state borrow.

use crate::{
    FileDrop, TextDragOrigin, TextDrop, diagnostics,
    graphics::Point,
    interaction::text_drag::Operation,
    platform::windowing::{
        DragEvent,
        win32::window::{
            WindowData,
            procedure::window_id,
            text_drag::{Ole, text_format},
        },
    },
};
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    slice,
};
use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, E_POINTER, HWND, POINT, POINTL, S_OK},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, FORMATETC, IDataObject, TYMED_HGLOBAL},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE,
                IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS},
        },
        UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper},
    },
    core::{Ref, Result, implement},
};
use windows_sys::Win32::{
    Foundation::{GetLastError, POINT as ClientPoint},
    Graphics::Gdi::ScreenToClient,
    System::Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};

pub(crate) struct Registration {
    hwnd: HWND,
    // Revoke while OLE is still initialized, including when Windows destroys
    // an owned popup during a tracking callback.
    _ole: Ole,
}

impl Registration {
    pub(crate) fn new(
        hwnd: windows_sys::Win32::Foundation::HWND,
        window: Weak<WindowData>,
    ) -> Result<Self> {
        let ole = Ole::enter()?;
        let hwnd = HWND(hwnd);
        // SAFETY: The live HWND and apartment belong to this UI thread. OLE
        // retains the target until WM_DESTROY revokes it. Its window is weak.
        unsafe {
            let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)
                .inspect_err(|e| {
                    diagnostics::report(format_args!("Cannot display Shell drag image: {e}"))
                })
                .ok();
            let target: IDropTarget = Target {
                hwnd,
                window,
                helper,
                offer: RefCell::default(),
            }
            .into();
            RegisterDragDrop(hwnd, &target)?;
        }
        Ok(Self { hwnd, _ole: ole })
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: This registration owns the live HWND's OLE target.
        if let Err(error) = unsafe { RevokeDragDrop(self.hwnd) } {
            diagnostics::report(format_args!("Cannot revoke text drop target: {error}"));
        }
    }
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    window: Weak<WindowData>,
    helper: Option<IDropTargetHelper>,
    // None means there is no supported representation. An editable origin is
    // trusted only when this window actually started that very OLE transfer.
    offer: RefCell<Option<Offer>>,
}

#[derive(Clone)]
enum Offer {
    Text(Option<Rc<TextDragOrigin>>),
    File(Rc<Path>),
}

#[derive(Clone, Copy)]
enum Delivery<'a> {
    Hover,
    Text(&'a str),
    File,
}

/// Explorer supplies UTF-16 paths in an OLE-owned HDROP. Read names once on
/// entry for hit testing; only the accepting widget opens the file on release.
fn single_file(data: &IDataObject, format: &FORMATETC) -> Result<Option<PathBuf>> {
    // SAFETY: Request a movable HGLOBAL and borrow it only while the medium is alive.
    // OLE owns the HDROP, so ReleaseStgMedium is its sole release operation.
    unsafe {
        let mut medium = data.GetData(format)?;
        let path = (|| {
            if medium.tymed != TYMED_HGLOBAL.0 as u32 {
                return None;
            }
            let handle = HDROP(medium.u.hGlobal.0);
            if handle.0.is_null() || DragQueryFileW(handle, u32::MAX, None) != 1 {
                return None;
            }
            let len = DragQueryFileW(handle, 0, None);
            let capacity = len.checked_add(1)?;
            if len == 0 {
                return None;
            }
            let mut name = vec![0; capacity as usize];
            if DragQueryFileW(handle, 0, Some(&mut name)) != len {
                return None;
            }
            Some(PathBuf::from(OsString::from_wide(&name[..len as usize])))
        })();
        ReleaseStgMedium(&mut medium);
        Ok(path)
    }
}

/// The Shell's text data object returns S_FALSE for an absent format. That
/// is a successful HRESULT, but only S_OK means the format is available.
fn offers_format(data: &IDataObject, format: &FORMATETC) -> bool {
    // SAFETY: Both descriptors remain live for this synchronous metadata query.
    unsafe { data.QueryGetData(format) == S_OK }
}

impl Offer {
    fn read(data: &IDataObject, origin: Option<Rc<TextDragOrigin>>) -> Option<Self> {
        let files = FORMATETC {
            cfFormat: CF_HDROP.0,
            ..text_format()
        };
        if offers_format(data, &files) {
            return match single_file(data, &files) {
                Ok(path) => path.map(|p| Offer::File(p.into())),
                Err(error) => {
                    diagnostics::report(format_args!("Cannot read dropped file list: {error}"));
                    None
                }
            };
        }
        offers_format(data, &text_format()).then_some(Self::Text(origin))
    }
}

impl Target {
    fn text_origin(&self, data: &IDataObject) -> Option<Rc<TextDragOrigin>> {
        self.window
            .upgrade()?
            .drag_origin
            .borrow()
            .as_ref()
            .filter(|(own, _)| own == data)
            .map(|(_, origin)| origin.clone())
    }

    fn leave(&self) {
        if let Some(window) = self.window.upgrade()
            && let Some(event_loop) = window.event_loop.upgrade()
        {
            event_loop.drag_target(window_id(self.hwnd.0), DragEvent::Leave);
        }
    }

    fn track(
        &self,
        offer: Option<&Offer>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        allowed: DROPEFFECT,
        delivery: Delivery<'_>,
    ) -> DROPEFFECT {
        let Some(offer) = offer else {
            return DROPEFFECT_NONE;
        };
        let Some(window) = self.window.upgrade() else {
            return DROPEFFECT_NONE;
        };
        let Some(event_loop) = window.event_loop.upgrade() else {
            return DROPEFFECT_NONE;
        };
        let mut client = ClientPoint { x: pt.x, y: pt.y };
        // SAFETY: Point belongs to this call; coordinates from OLE are screen pixels.
        if unsafe { ScreenToClient(self.hwnd.0, &mut client) } == 0 {
            return DROPEFFECT_NONE;
        }
        let scale = window.scale_factor.get() as f32;
        let position = Point::new(client.x as f32 / scale, client.y as f32 / scale);
        let caret = Cell::new(None);
        let origin = match offer {
            Offer::File(path) => {
                if !allowed.contains(DROPEFFECT_COPY) {
                    self.leave();
                    return DROPEFFECT_NONE;
                }
                event_loop.drag_target(
                    window_id(self.hwnd.0),
                    DragEvent::File(FileDrop::new(
                        position,
                        path,
                        matches!(delivery, Delivery::File),
                        &caret,
                    )),
                );
                return if caret.get().is_some() {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
            Offer::Text(origin) => origin,
        };
        let Some((operation, effect)) = choose_effect(allowed, keys, origin.is_some()) else {
            self.leave();
            return DROPEFFECT_NONE;
        };
        event_loop.drag_target(
            window_id(self.hwnd.0),
            DragEvent::Text(TextDrop {
                position,
                origin: origin.as_ref(),
                operation,
                text: match delivery {
                    Delivery::Text(text) => Some(text),
                    _ => None,
                },
                caret: &caret,
            }),
        );
        if caret.get().is_some() {
            effect
        } else {
            DROPEFFECT_NONE
        }
    }
}

// Chromium moves an editable selection within its own document unless Ctrl
// requests a copy. An external offer defaults to copy; always intersect the
// choice with the operations the source actually supports.
fn choose_effect(
    allowed: DROPEFFECT,
    keys: MODIFIERKEYS_FLAGS,
    local: bool,
) -> Option<(Operation, DROPEFFECT)> {
    let copy = allowed.contains(DROPEFFECT_COPY);
    let moving = allowed.contains(DROPEFFECT_MOVE);
    if keys.contains(MK_CONTROL) {
        return (copy && !keys.contains(MK_SHIFT)).then_some((Operation::Copy, DROPEFFECT_COPY));
    }
    if keys.contains(MK_SHIFT) {
        return moving.then_some((Operation::Move, DROPEFFECT_MOVE));
    }
    if moving && (local || !copy) {
        Some((Operation::Move, DROPEFFECT_MOVE))
    } else {
        copy.then_some((Operation::Copy, DROPEFFECT_COPY))
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE lends the effect for this synchronous callback.
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let data = data.ok()?;
        let offer = Offer::read(data, self.text_origin(data));
        *self.offer.borrow_mut() = offer.clone();
        *effect = self.track(offer.as_ref(), keys, pt, *effect, Delivery::Hover);
        if let Some(helper) = &self.helper {
            // SAFETY: OLE lends the object and coordinates through this call.
            feedback(unsafe { helper.DragEnter(self.hwnd, data, &point(pt), *effect) });
        }
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE lends the effect for this synchronous callback.
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let offer = self.offer.borrow().clone();
        *effect = self.track(offer.as_ref(), keys, pt, *effect, Delivery::Hover);
        if let Some(helper) = &self.helper {
            // SAFETY: Coordinates are screen pixels valid for this call.
            feedback(unsafe { helper.DragOver(&point(pt), *effect) });
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.offer.take();
        self.leave();
        if let Some(helper) = &self.helper {
            // SAFETY: This helper belongs to this target's apartment.
            feedback(unsafe { helper.DragLeave() });
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE lends the effect for this synchronous callback.
        let effect = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        let allowed = *effect;
        *effect = DROPEFFECT_NONE;
        let offer = self.offer.take();
        let data = data.ok()?;
        if matches!(offer, Some(Offer::File(_))) {
            *effect = self.track(offer.as_ref(), keys, pt, allowed, Delivery::File);
        } else if self.track(offer.as_ref(), keys, pt, allowed, Delivery::Hover) != DROPEFFECT_NONE
        {
            match read_text(data) {
                Ok(text) => {
                    *effect = self.track(offer.as_ref(), keys, pt, allowed, Delivery::Text(&text))
                }
                Err(error) => {
                    diagnostics::report(format_args!("Cannot read dropped text: {error}"))
                }
            }
        }
        self.leave();
        if let Some(helper) = &self.helper {
            // SAFETY: The data and point remain valid through Drop.
            feedback(unsafe { helper.Drop(data, &point(pt), *effect) });
        }
        Ok(())
    }
}

fn point(pt: &POINTL) -> POINT {
    POINT { x: pt.x, y: pt.y }
}

fn feedback(result: Result<()>) {
    // Sources without a Shell drag image (including ordinary WinForms
    // sources) legitimately omit that format. Their text is still usable.
    if let Err(error) = result
        && error.code() != DV_E_FORMATETC
    {
        diagnostics::report(format_args!("Cannot display drag feedback: {error}"));
    }
}

pub(crate) fn read_text(data: &IDataObject) -> crate::GuiResult<String> {
    // SAFETY: We request an owned storage medium for a specific format and
    // release it exactly once after unlocking. No pointer outlives its lock.
    unsafe {
        let mut medium = data.GetData(&text_format())?;
        let result = (|| {
            if medium.tymed != TYMED_HGLOBAL.0 as u32 {
                return Err(std::io::Error::other("unexpected text storage medium").into());
            }
            let handle = medium.u.hGlobal.0;
            let bytes = GlobalSize(handle);
            if bytes < 2 || bytes > isize::MAX as usize {
                return Err(std::io::Error::other("invalid text storage size").into());
            }
            let ptr = GlobalLock(handle).cast::<u16>();
            if ptr.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let units = slice::from_raw_parts(ptr, bytes / 2);
            let text = units
                .iter()
                .position(|&v| v == 0)
                .map(|end| String::from_utf16_lossy(&units[..end]));
            if GlobalUnlock(handle) == 0 && GetLastError() != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            text.ok_or_else(|| std::io::Error::other("unterminated Unicode text").into())
        })();
        ReleaseStgMedium(&mut medium);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_text_drag_uses_the_text_format_and_preserves_its_origin() {
        use crate::platform::windowing::win32::window::text_drag::unicode_data;

        let _ole = Ole::enter().unwrap();
        let text = "Grüße 🎨";
        let data = unicode_data(text).unwrap();
        let origin = Rc::new(TextDragOrigin { text: text.into() });
        assert!(matches!(Offer::read(&data, Some(origin.clone())),
            Some(Offer::Text(Some(found))) if Rc::ptr_eq(&found, &origin)));
        assert!(matches!(Offer::read(&data, None), Some(Offer::Text(None))));
        assert_eq!(read_text(&data).unwrap(), text);
    }

    #[test]
    fn shell_file_lists_take_precedence_over_text_and_require_one_file() {
        use crate::platform::windowing::win32::window::text_drag::{set_bytes, unicode_data};
        use windows::Win32::UI::Shell::DROPFILES;

        let _ole = Ole::enter().unwrap();
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ..text_format()
        };
        let first = r"C:\Fixture\Grüße 🖌.PNG";
        for names in [vec![first], vec![first, r"C:\Fixture\second.png"]] {
            // DROPFILES is a packed header of five 32-bit fields. Explorer
            // follows it with a double-NUL-terminated list of UTF-16 names.
            let mut bytes = Vec::from(bytemuck::cast_slice::<u32, u8>(&[
                size_of::<DROPFILES>() as u32,
                0,
                0,
                0,
                1,
            ]));
            let units: Vec<u16> = names
                .iter()
                .flat_map(|s| s.encode_utf16().chain([0]))
                .chain([0])
                .collect();
            bytes.extend_from_slice(bytemuck::cast_slice(&units));
            let data = unicode_data("secondary text representation").unwrap();
            set_bytes(&data, &format, &bytes).unwrap();
            let offer = Offer::read(&data, None);
            if names.len() == 1 {
                assert!(
                    matches!(offer, Some(Offer::File(path)) if path.as_ref() == Path::new(first))
                );
            } else {
                assert!(offer.is_none());
            }
        }
    }

    #[test]
    fn shell_object_without_files_or_text_is_rejected() {
        use windows::Win32::UI::Shell::SHCreateDataObject;

        let _ole = Ole::enter().unwrap();
        // SAFETY: This test owns an initialized OLE apartment and requests an empty object.
        let data: IDataObject = unsafe { SHCreateDataObject(None, None, None) }.unwrap();
        assert!(Offer::read(&data, None).is_none());
    }

    #[test]
    fn modifiers_respect_source_permissions_and_editable_origin() {
        let both = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        let neutral = MODIFIERKEYS_FLAGS::default();
        for (allowed, keys, local, expected) in [
            (both, neutral, true, DROPEFFECT_MOVE),
            (both, neutral, false, DROPEFFECT_COPY),
            (both, MK_CONTROL, true, DROPEFFECT_COPY),
            (DROPEFFECT_MOVE, neutral, false, DROPEFFECT_MOVE),
            (DROPEFFECT_MOVE, MK_CONTROL, false, DROPEFFECT_NONE),
            (DROPEFFECT_COPY, MK_SHIFT, true, DROPEFFECT_NONE),
            (both, MK_CONTROL | MK_SHIFT, false, DROPEFFECT_NONE),
        ] {
            assert_eq!(
                choose_effect(allowed, keys, local).map_or(DROPEFFECT_NONE, |(_, effect)| effect),
                expected
            );
        }
    }
}
