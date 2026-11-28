//! One OLE text drop target per live HWND. The Shell draws the drag image,
//! while the GUI hit-tests the current position and owns every editing decision.
//! Foreign data is requested only on drop, outside any widget or state borrow.

use crate::{
    TextDragOrigin, TextDrop, diagnostics,
    graphics::Point,
    interaction::text_drag::Operation,
    platform::windowing::{
        TextDragEvent,
        win32::window::{
            WindowData,
            procedure::window_id,
            text_drag::{Ole, text_format},
        },
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    slice,
};
use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, E_POINTER, HWND, POINT, POINTL},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject, TYMED_HGLOBAL},
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS},
        },
        UI::Shell::{CLSID_DragDropHelper, IDropTargetHelper},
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
    // None means the object offers no Unicode text. An editable origin is
    // trusted only when this window actually started that very OLE transfer.
    offer: RefCell<Option<Offer>>,
}

#[derive(Clone)]
struct Offer {
    origin: Option<Rc<TextDragOrigin>>,
}

impl Target {
    fn offer(&self, data: &IDataObject) -> Option<Offer> {
        // SAFETY: Query metadata without triggering delayed rendering.
        if unsafe { data.QueryGetData(&text_format()) }.is_err() {
            return None;
        }
        let window = self.window.upgrade()?;
        let origin = window
            .drag_origin
            .borrow()
            .as_ref()
            .filter(|(own, _)| own == data)
            .map(|(_, origin)| origin.clone());
        Some(Offer { origin })
    }

    fn leave(&self) {
        if let Some(window) = self.window.upgrade()
            && let Some(event_loop) = window.event_loop.upgrade()
        {
            event_loop.text_drag_target(window_id(self.hwnd.0), TextDragEvent::Leave);
        }
    }

    fn track(
        &self,
        offer: Option<&Offer>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        allowed: DROPEFFECT,
        text: Option<&str>,
    ) -> DROPEFFECT {
        let Some(offer) = offer else {
            return DROPEFFECT_NONE;
        };
        let Some((operation, effect)) = choose_effect(allowed, keys, offer.origin.is_some()) else {
            self.leave();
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
        let caret = Cell::new(None);
        event_loop.text_drag_target(
            window_id(self.hwnd.0),
            TextDragEvent::At(TextDrop {
                position: Point::new(client.x as f32 / scale, client.y as f32 / scale),
                origin: offer.origin.as_ref(),
                operation,
                text,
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
        let offer = self.offer(data);
        *self.offer.borrow_mut() = offer.clone();
        *effect = self.track(offer.as_ref(), keys, pt, *effect, None);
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
        *effect = self.track(offer.as_ref(), keys, pt, *effect, None);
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
        self.offer.take();
        let data = data.ok()?;
        let offer = self.offer(data);
        if self.track(offer.as_ref(), keys, pt, allowed, None) != DROPEFFECT_NONE {
            match read_text(data) {
                Ok(text) => *effect = self.track(offer.as_ref(), keys, pt, allowed, Some(&text)),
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
