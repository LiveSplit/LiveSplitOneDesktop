//! Implements the plain-text ACP operations used by a Windows edit session.
//! The field lives on the calling STA. Windows owns every ABI buffer for the
//! duration of its call. A lock lends a UTF-16 snapshot and edits are projected
//! back after the sink returns, so Windows never reenters a borrowed widget.

use crate::{
    graphics::Rect,
    platform::windowing::win32::tsf::{
        attributes::{self, Resolver},
        client::{Buffer, Client},
        composition::{self, Composition},
        live::Surface,
        locks::Locks,
        notifications::Published,
        reconversion::Request,
        scope::Scope,
    },
    text::editor::RangeLayout,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, HWND, POINT, RECT, S_OK},
        System::{
            Com::{FORMATETC, IDataObject},
            Ole::{CONNECT_E_ADVISELIMIT, CONNECT_E_NOCONNECTION},
        },
        UI::TextServices::*,
    },
    core::{BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement},
};

// A store-defined cookie identifies this document's single view to TSF.
const VIEW: u32 = 1;

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    revision: u64,
    layout: Option<RangeLayout>,
    origin: (i32, i32),
    scale: f32,
}

#[implement(ITextStoreACP, ITfContextOwnerCompositionSink, ITfTextEditSink)]
pub(crate) struct Store {
    client: Rc<dyn Client>,
    surface: Surface,
    last_layout: Cell<Option<Layout>>,
    published: RefCell<Published>,
    composition: Composition,
    owner_confirming: Cell<bool>,
    attributes: Rc<dyn Resolver>,
    sink: RefCell<Option<ITextStoreACPSink>>,
    mask: Cell<u32>,
    requested_scope: Cell<bool>,
    current: RefCell<Option<Buffer>>,
    // A processor observed its transaction before projection failed. No later
    // lock can safely reuse its ranges, even if the field is still focused.
    disconnected: Cell<bool>,
    locks: Locks,
    // OnStartComposition sees the document after any earlier SetText calls
    // in the same grant. Keep their exact ACP deltas until that grant ends.
    // Reuse the allocation. Read locks and ordinary keyboard input add none.
    replacements: RefCell<Vec<TS_TEXTCHANGE>>,
    pending_surrogate: Cell<Option<(u16, u64)>>,
}

impl Store {
    pub(crate) fn new(
        client: Rc<dyn Client>,
        attributes: Rc<dyn Resolver>,
        surface: Surface,
    ) -> Result<Self> {
        let published = RefCell::new(Published::capture(&*client)?);
        Ok(Self {
            client,
            surface,
            last_layout: Cell::default(),
            published,
            composition: Default::default(),
            owner_confirming: Cell::new(false),
            attributes,
            sink: RefCell::default(),
            mask: Cell::default(),
            requested_scope: Cell::default(),
            current: RefCell::default(),
            disconnected: Cell::new(false),
            locks: Locks::default(),
            replacements: RefCell::default(),
            pending_surrogate: Cell::default(),
        })
    }

    fn connected(&self) -> Result<()> {
        if self.disconnected.get() {
            return Err(TF_E_DISCONNECTED.into());
        }
        Ok(())
    }

    fn access<R>(&self, write: bool, f: impl FnOnce(&mut Buffer) -> Result<R>) -> Result<R> {
        self.connected()?;
        if self.locks.held.get() == 0 || (write && self.locks.held.get() != TS_LF_READWRITE.0) {
            return Err(TS_E_NOLOCK.into());
        }
        if let Some(window) = self.surface.window() {
            window.handle()?;
        }
        let rev = self.client.revision()?;
        let mut current = self.current.borrow_mut();
        let buffer = current.as_mut().ok_or(TS_E_NOLOCK)?;
        if buffer.revision != rev {
            return Err(TF_E_DISCONNECTED.into());
        }
        if write && buffer.private {
            return Err(TS_E_READONLY.into());
        }
        f(buffer)
    }

    fn grant(&self, flags: u32) -> Result<HRESULT> {
        // A service may retain a disconnected store past blur or WM_DESTROY.
        // Widget focus can still be live when a popup owns native focus.
        let sink = self.sink.borrow().clone().ok_or(E_FAIL)?;
        self.current.replace(Some(self.snapshot()?));
        self.replacements.borrow_mut().clear();
        self.locks.held.set(flags);
        // SAFETY: The advised sink and this store share the current STA.
        // No borrow of the sink slot, buffer or field crosses this callback.
        let result = unsafe { sink.OnLockGranted(TEXT_STORE_LOCK_FLAGS(flags)) };
        self.locks.held.set(0);
        let buffer = self.current.take().ok_or(TS_E_NOLOCK)?;
        if let Err(error) = self.project(buffer) {
            self.disconnected.set(true);
            if let Some(window) = self.surface.window() {
                // Reach Host::sync even when this was the only native edit.
                window.edited(false);
            }
            return Err(error);
        }
        Ok(result.map_or_else(|e| e.code(), |()| S_OK))
    }

    fn project(&self, buffer: Buffer) -> Result<()> {
        let revision = buffer.revision;
        let target = self.composition.target();
        let composing = self.composition.current()?;
        let marked = composing.is_some();
        if let Some(window) = self.surface.window() {
            // OnLockGranted may itself have pumped the focus change.
            window.handle()?;
        }
        self.client.finish(
            buffer,
            target,
            composing,
            self.composition.runs.borrow().clone(),
            self.owner_confirming.get(),
        )?;
        // TSF already tracked its own edits. Install the projected version
        // silently so the next application change describes the correct range.
        if self.client.revision()? != revision {
            self.published.replace(Published::capture(&*self.client)?);
            if let Some(window) = self.surface.window() {
                window.edited(marked);
            }
        }
        Ok(())
    }

    /// Read the same focus-bound document used for native locks. Never expose
    /// a credential or a partially applied write to a compatibility IME.
    pub(crate) fn ime_request(&self, request: Request<'_>) -> isize {
        if self.locks.held.get() != 0 {
            return 0;
        }
        self.reply_ime(request).unwrap_or(0)
    }

    fn snapshot(&self) -> Result<Buffer> {
        self.connected()?;
        if let Some(window) = self.surface.window() {
            window.handle()?;
        }
        let revision = self.client.revision()?;
        match self.published.borrow().transaction(revision) {
            Some(buffer) => Ok(buffer),
            None => self.client.snapshot(),
        }
    }

    fn reply_ime(&self, request: Request<'_>) -> Result<isize> {
        let buffer = self.snapshot()?;
        if buffer.private {
            return Ok(0);
        }
        let selection = buffer.range(buffer.selection.acpStart, buffer.selection.acpEnd)?;
        let marked = self
            .composition
            .current()?
            .map(|r| buffer.range(r.start, r.end))
            .transpose()?;
        Ok(request.reply(&buffer, selection, marked, |range| {
            let (bounds, _) = self.client.extent(range, buffer.revision).ok()?;
            self.screen_rect(bounds).ok()
        }))
    }

    pub(crate) fn private(&self) -> bool {
        self.published.borrow().private
    }

    pub(crate) fn disconnect(&self) {
        self.disconnected.set(true);
        self.client.disconnect();
    }

    /// A TIP or another text client may send WM_CHAR without a key press.
    /// Keep a split surrogate on this focus-scoped document and revision, so
    /// switching fields or moving the caret cannot complete the old scalar.
    pub(crate) fn character(&self, unit: u16, finish: impl FnOnce() -> Result<()>) -> Result<()> {
        self.connected()?;
        if self.locks.held.get() != 0 {
            return Err(TS_E_SYNCHRONOUS.into());
        }
        let revision = self.client.revision()?;
        let previous = self.pending_surrogate.take();
        if (0xd800..=0xdbff).contains(&unit) {
            self.pending_surrogate.set(Some((unit, revision)));
            return Ok(());
        }
        let character = if (0xdc00..=0xdfff).contains(&unit) {
            let Some((high, _)) = previous.filter(|(_, seen)| *seen == revision) else {
                return Ok(());
            };
            char::decode_utf16([high, unit])
                .next()
                .and_then(|scalar| scalar.ok())
        } else {
            char::from_u32(u32::from(unit))
        };
        if let Some(ch) = character {
            if self.composing() {
                finish()?;
            }
            if let Some(window) = self.surface.window() {
                // Finishing can synchronously hand focus to another document.
                window.handle()?;
            }
            if self.client.insert_character(ch)?
                && let Some(window) = self.surface.window()
            {
                window.edited(false);
            }
        }
        Ok(())
    }

    /// The caller needs committed text before applying another input. Keep
    /// that intent through the reentrant grant issued by TerminateComposition.
    pub(crate) fn confirm(&self, context: &ITfContext) -> Result<()> {
        let owner = context.cast::<ITfContextOwnerCompositionServices>()?;
        let previous = self.owner_confirming.replace(true);
        // SAFETY: Both the store and the context live on this calling STA.
        let result = unsafe { owner.TerminateComposition(None) };
        self.owner_confirming.set(previous);
        result
    }

    pub(crate) fn composing(&self) -> bool {
        self.composition.active()
    }

    pub(crate) fn field_changed(&self) -> Result<()> {
        self.connected()?;
        if self.locks.held.get() != 0 {
            return Err(TS_E_SYNCHRONOUS.into());
        }
        if self.client.revision()? == self.published.borrow().revision {
            return Ok(());
        }
        let next = Published::capture(&*self.client)?;
        let changes = self.published.borrow().changes(&next, self.mask.get());
        self.published.replace(next);
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            changes.notify(&sink)?;
        }
        Ok(())
    }

    pub(crate) fn layout_changed(&self) -> Result<bool> {
        let sink = self.sink.borrow().clone();
        if self.mask.get() & TS_AS_LAYOUT_CHANGE != 0
            && let Some(sink) = sink
        {
            let (revision, layout) = self.client.layout()?;
            let (origin, scale) = self.surface.placement()?;
            let next = Layout {
                revision,
                layout,
                origin,
                scale,
            };
            if self.last_layout.replace(Some(next)) == Some(next) {
                return Ok(false);
            }
            // SAFETY: The view cookie identifies the one view of this live store.
            if let Err(e) = unsafe { sink.OnLayoutChange(TS_LC_CHANGE, VIEW) } {
                self.last_layout.set(None);
                return Err(e);
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn screen_rect(&self, bounds: Rect) -> Result<RECT> {
        let ((x, y), scale) = self.surface.placement()?;
        Ok(if bounds.is_empty() {
            RECT::default()
        } else {
            RECT {
                left: x.saturating_add((bounds.left * scale).floor() as i32),
                top: y.saturating_add((bounds.top * scale).floor() as i32),
                right: x.saturating_add((bounds.right * scale).ceil() as i32),
                bottom: y.saturating_add((bounds.bottom * scale).ceil() as i32),
            }
        })
    }

    fn replace(&self, start: i32, end: i32, text: &[u16]) -> Result<TS_TEXTCHANGE> {
        self.access(true, |b| {
            let range = b.editable_range(start, end)?;
            if char::decode_utf16(text.iter().copied()).any(|c| c.is_err()) {
                return Err(TS_E_INVALIDPOS.into());
            }
            let len = b.text.len() - range.len();
            if text.len() > i32::MAX as usize - len {
                return Err(TS_E_INVALIDPOS.into());
            }
            let new_end = start + text.len() as i32;
            Rc::make_mut(&mut b.text).splice(range, text.iter().copied());
            b.selection = TS_SELECTION_ACP {
                acpStart: start,
                acpEnd: new_end,
                style: TS_SELECTIONSTYLE {
                    ase: TS_AE_END,
                    fInterimChar: false.into(),
                },
            };
            b.edited = true;
            let change = TS_TEXTCHANGE {
                acpStart: start,
                acpOldEnd: end,
                acpNewEnd: new_end,
            };
            self.replacements.borrow_mut().push(change);
            Ok(change)
        })
    }
}

// Read only the caller-declared UTF-16 payload. A null empty string represents
// deletion, which must remain distinct from the absence of an edit.
/// # Safety
/// A nonempty buffer must be valid and readable for `len` units for the borrow.
unsafe fn units(s: &PCWSTR, len: u32) -> Result<&[u16]> {
    if len == 0 {
        return Ok(&[]);
    }
    if s.is_null() {
        return Err(E_INVALIDARG.into());
    }
    // SAFETY: The caller guarantees the length and lifetime specified above.
    Ok(unsafe { std::slice::from_raw_parts(s.0, len as usize) })
}

impl ITfTextEditSink_Impl for Store_Impl {
    fn OnEndEdit(
        &self,
        context: Ref<ITfContext>,
        cookie: u32,
        _: Ref<ITfEditRecord>,
    ) -> Result<()> {
        // Arrow navigation can change only GUID_PROP_ATTRIBUTE. Read with
        // Windows' end-edit cookie while the service still holds our grant.
        // Widget updates wait until OnLockGranted returns, as for text edits.
        if let Some(range) = self.composition.range()? {
            let runs = attributes::read(context.ok()?, cookie, &range, &*self.attributes)?;
            self.composition.runs.replace(runs.into());
        }
        Ok(())
    }
}

impl ITfContextOwnerCompositionSink_Impl for Store_Impl {
    fn OnStartComposition(&self, view: Ref<ITfCompositionView>) -> Result<BOOL> {
        self.access(true, |_| Ok(()))?;
        self.composition.start(view, |span| {
            composition::original_range(span, &self.replacements.borrow())
        })
    }

    fn OnUpdateComposition(
        &self,
        _view: Ref<ITfCompositionView>,
        _new: Ref<ITfRange>,
    ) -> Result<()> {
        // Windows updates the native extent. Reconcile it after OnLockGranted
        // returns, when the whole service edit is visible.
        Ok(())
    }

    fn OnEndComposition(&self, _view: Ref<ITfCompositionView>) -> Result<()> {
        if let Some(window) = self.surface.window() {
            window.composition_ended();
        }
        self.composition.end();
        Ok(())
    }
}

impl ITextStoreACP_Impl for Store_Impl {
    fn AdviseSink(&self, iid: *const GUID, obj: Ref<IUnknown>, mask: u32) -> Result<()> {
        // SAFETY: COM supplies a readable interface ID for this call.
        if iid.is_null() || unsafe { *iid } != ITextStoreACPSink::IID {
            return Err(E_INVALIDARG.into());
        }
        let new: ITextStoreACPSink = obj.ok()?.cast()?;
        let previous = self.sink.borrow().clone();
        if let Some(old) = previous
            && old.cast::<IUnknown>()? != new.cast::<IUnknown>()?
        {
            return Err(CONNECT_E_ADVISELIMIT.into());
        }
        self.last_layout.set(None);
        self.sink.replace(Some(new));
        self.mask.set(mask);
        Ok(())
    }

    fn UnadviseSink(&self, obj: Ref<IUnknown>) -> Result<()> {
        let old = self.sink.borrow().clone().ok_or(CONNECT_E_NOCONNECTION)?;
        if old.cast::<IUnknown>()? != *obj.ok()? {
            return Err(CONNECT_E_NOCONNECTION.into());
        }
        self.sink.take();
        self.mask.set(0);
        Ok(())
    }

    fn RequestLock(&self, flags: u32) -> Result<HRESULT> {
        self.locks.request(flags, |access| self.grant(access))
    }

    fn GetStatus(&self) -> Result<TS_STATUS> {
        self.connected()?;
        Ok(TS_STATUS {
            dwDynamicFlags: if self.client.scope()? == IS_PRIVATE {
                TS_SD_READONLY
            } else {
                0
            },
            dwStaticFlags: TS_SS_NOHIDDENTEXT,
        })
    }

    fn GetEndACP(&self) -> Result<i32> {
        self.access(false, |b| Ok(b.text.len() as i32))
    }

    fn QueryInsert(
        &self,
        start: i32,
        end: i32,
        length: u32,
        out_start: *mut i32,
        out_end: *mut i32,
    ) -> Result<()> {
        if out_start.is_null() || out_end.is_null() {
            return Err(E_INVALIDARG.into());
        }
        if start > end {
            return Err(E_INVALIDARG.into());
        }
        let query = |buffer: &Buffer| {
            if buffer.private {
                return Err(TS_E_READONLY.into());
            }
            let limit = buffer.text.len() as i32;
            let (start, end) = (start.clamp(0, limit), end.clamp(0, limit));
            buffer.editable_range(start, end)?;
            let inserted = i32::try_from(length).map_err(|_| TS_E_INVALIDPOS)?;
            (limit - (end - start))
                .checked_add(inserted)
                .ok_or(TS_E_INVALIDPOS)?;
            // A zero-length query asks which existing range is editable.
            // A replacement selects the inserted units in the resulting text.
            Ok((start, if length == 0 { end } else { start + inserted }))
        };
        // QueryInsert is a preflight: services may call it before obtaining
        // a lock, or after earlier edits inside the lock they already hold.
        let (first, last) = if self.locks.held.get() == 0 {
            query(&self.snapshot()?)?
        } else {
            self.access(false, |buffer| query(buffer))?
        };
        // SAFETY: Both required out parameters are checked and writable by contract.
        unsafe {
            out_start.write(first);
            out_end.write(last);
        }
        Ok(())
    }

    fn GetSelection(
        &self,
        index: u32,
        count: u32,
        out: *mut TS_SELECTION_ACP,
        fetched: *mut u32,
    ) -> Result<()> {
        if fetched.is_null() || (count != 0 && out.is_null()) {
            return Err(E_INVALIDARG.into());
        }
        let selection = self.access(false, |b| Ok(b.selection))?;
        let has = count > 0 && (index == 0 || index == TS_DEFAULT_SELECTION);
        // SAFETY: The caller provides one writable entry when the count allows it.
        unsafe {
            fetched.write(u32::from(has));
            if has {
                out.write(selection)
            }
        }
        Ok(())
    }

    fn SetSelection(&self, count: u32, selection: *const TS_SELECTION_ACP) -> Result<()> {
        if count != 1 || selection.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: The caller supplied one readable selection.
        let selection = unsafe { *selection };
        self.access(true, |b| {
            b.editable_range(selection.acpStart, selection.acpEnd)?;
            b.selection = selection;
            b.selected = true;
            Ok(())
        })
    }

    fn GetText(
        &self,
        start: i32,
        end: i32,
        out: PWSTR,
        capacity: u32,
        copied: *mut u32,
        runs: *mut TS_RUNINFO,
        run_capacity: u32,
        run_count: *mut u32,
        next: *mut i32,
    ) -> Result<()> {
        if copied.is_null()
            || run_count.is_null()
            || next.is_null()
            || (capacity != 0 && out.is_null())
            || (run_capacity != 0 && runs.is_null())
        {
            return Err(E_INVALIDARG.into());
        }
        self.access(false, |b| {
            let range = b.range(start, if end == -1 { b.text.len() as i32 } else { end })?;
            let n = if capacity == 0 && run_capacity != 0 {
                range.len()
            } else {
                range.len().min(capacity as usize)
            };
            let has_run = n > 0 && run_capacity > 0;
            // SAFETY: Each output is bounded by the supplied capacity. Text is
            // length-delimited. A one-unit buffer can end inside a surrogate pair.
            unsafe {
                if capacity != 0 && n != 0 {
                    std::ptr::copy_nonoverlapping(b.text[range.start..].as_ptr(), out.0, n);
                }
                copied.write(if capacity == 0 { 0 } else { n as u32 });
                run_count.write(u32::from(has_run));
                if has_run {
                    runs.write(TS_RUNINFO {
                        uCount: n as u32,
                        r#type: TS_RT_PLAIN,
                    })
                }
                next.write(start + n as i32);
            }
            Ok(())
        })
    }

    fn SetText(
        &self,
        _flags: u32,
        start: i32,
        end: i32,
        s: &PCWSTR,
        len: u32,
    ) -> Result<TS_TEXTCHANGE> {
        // SAFETY: TSF supplies len UTF-16 units for the duration of this call.
        self.replace(start, end, unsafe { units(s, len)? })
    }

    fn InsertTextAtSelection(
        &self,
        flags: u32,
        s: &PCWSTR,
        len: u32,
        start: *mut i32,
        end: *mut i32,
        change: *mut TS_TEXTCHANGE,
    ) -> Result<()> {
        let q = self.access(false, |b| Ok(b.selection))?;
        let mut last = q.acpEnd;
        if flags & TS_IAS_QUERYONLY == 0 {
            // SAFETY: TSF supplies len UTF-16 units for this call.
            let delta = self.replace(q.acpStart, q.acpEnd, unsafe { units(s, len)? })?;
            last = delta.acpNewEnd;
            if !change.is_null() {
                // SAFETY: Optional writable output supplied by TSF.
                unsafe { change.write(delta) }
            }
        }
        if flags & TS_IAS_NOQUERY == 0 {
            // SAFETY: Optional writable outputs are checked separately.
            unsafe {
                if !start.is_null() {
                    start.write(q.acpStart)
                }
                if !end.is_null() {
                    end.write(last)
                }
            }
        }
        Ok(())
    }

    fn GetActiveView(&self) -> Result<u32> {
        Ok(VIEW)
    }

    fn GetTextExt(
        &self,
        view: u32,
        start: i32,
        end: i32,
        rect: *mut RECT,
        clipped: *mut BOOL,
    ) -> Result<()> {
        if view != VIEW || rect.is_null() || clipped.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let (range, rev) = self.access(false, |b| {
            if b.edited {
                return Err(TS_E_NOLAYOUT.into());
            }
            Ok((b.editable_range(start, end)?, b.revision))
        })?;
        let (bounds, cut) = self.client.extent(range, rev)?;
        let screen = self.screen_rect(bounds)?;
        // SAFETY: Both required output buffers belong to the caller.
        unsafe {
            rect.write(screen);
            clipped.write(cut.into())
        }
        Ok(())
    }

    fn GetWnd(&self, view: u32) -> Result<HWND> {
        if view != VIEW {
            return Err(E_INVALIDARG.into());
        }
        self.surface
            .window()
            .map_or_else(|| Ok(HWND::default()), |window| window.handle())
    }

    fn QueryInsertEmbedded(&self, _guid: *const GUID, _format: *const FORMATETC) -> Result<BOOL> {
        Ok(false.into())
    }

    fn RequestSupportedAttrs(&self, _flags: u32, count: u32, attrs: *const GUID) -> Result<()> {
        if count != 0 && attrs.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: A nonempty caller buffer contains exactly count readable IDs.
        self.requested_scope.set(
            count > 0
                && unsafe { std::slice::from_raw_parts(attrs, count as usize) }
                    .contains(&GUID_PROP_INPUTSCOPE),
        );
        Ok(())
    }

    fn RequestAttrsAtPosition(
        &self,
        _pos: i32,
        count: u32,
        attrs: *const GUID,
        flags: u32,
    ) -> Result<()> {
        self.RequestSupportedAttrs(flags, count, attrs)
    }

    fn RequestAttrsTransitioningAtPosition(
        &self,
        _pos: i32,
        _count: u32,
        _attrs: *const GUID,
        _flags: u32,
    ) -> Result<()> {
        self.requested_scope.set(false);
        Ok(())
    }

    fn RetrieveRequestedAttrs(
        &self,
        count: u32,
        attrs: *mut TS_ATTRVAL,
        fetched: *mut u32,
    ) -> Result<()> {
        if fetched.is_null() || (count != 0 && attrs.is_null()) {
            return Err(E_INVALIDARG.into());
        }
        self.connected()?;
        let mut copied = 0;
        if count > 0 && self.requested_scope.replace(false) {
            let scope: ITfInputScope = Scope(self.client.scope()?).into();
            let attr = TS_ATTRVAL {
                idAttr: GUID_PROP_INPUTSCOPE,
                dwOverlapId: 0,
                varValue: scope.cast::<IUnknown>()?.into(),
            };
            // SAFETY: The first writable attribute receives ownership of its VARIANT.
            unsafe { attrs.write(attr) }
            copied = 1;
        }
        // SAFETY: Required caller-owned result count.
        unsafe { fetched.write(copied) }
        Ok(())
    }

    // The fields expose plain text. Embedded objects, formatted data and
    // handwriting hit testing have no representation in the editor.
    fn GetFormattedText(&self, _start: i32, _end: i32) -> Result<IDataObject> {
        Err(E_NOTIMPL.into())
    }

    fn GetEmbedded(&self, _pos: i32, _service: *const GUID, _iid: *const GUID) -> Result<IUnknown> {
        Err(TS_E_NOOBJECT.into())
    }

    fn InsertEmbedded(
        &self,
        _flags: u32,
        _start: i32,
        _end: i32,
        _data: Ref<IDataObject>,
    ) -> Result<TS_TEXTCHANGE> {
        Err(E_NOTIMPL.into())
    }

    fn InsertEmbeddedAtSelection(
        &self,
        _flags: u32,
        _data: Ref<IDataObject>,
        _start: *mut i32,
        _end: *mut i32,
        _change: *mut TS_TEXTCHANGE,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn FindNextAttrTransition(
        &self,
        _start: i32,
        halt: i32,
        _count: u32,
        _attrs: *const GUID,
        _flags: u32,
        next: *mut i32,
        found: *mut BOOL,
        offset: *mut i32,
    ) -> Result<()> {
        if next.is_null() || found.is_null() || offset.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // Scope is uniform across a field. Windows needs a successful search
        // with no transition to enumerate the range of an application property.
        // SAFETY: All three required caller-owned outputs are writable.
        unsafe {
            next.write(halt);
            found.write(false.into());
            offset.write(0);
        }
        Ok(())
    }

    fn GetACPFromPoint(&self, _view: u32, _pt: *const POINT, _flags: u32) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }

    fn GetScreenExt(&self, view: u32) -> Result<RECT> {
        if view != VIEW {
            return Err(E_INVALIDARG.into());
        }
        if let Some(bounds) = self.client.control_bounds()? {
            return self.screen_rect(bounds);
        }
        // Chromium also falls back to the HWND client area before the focused
        // control has published its first layout. A windowless view is hidden.
        self.surface
            .window()
            .map_or_else(|| Ok(RECT::default()), |window| window.bounds())
    }
}
