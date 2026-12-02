//! Drives the production text store through Windows-issued edit cookies on
//! an isolated STA. The fixture suppresses installed IMEs and layout switches.

use super::{
    Activated, Pushed,
    attributes::{DisplayAttributes, Resolver},
    live::{KeyboardPolicy, Surface},
    reconversion,
    store::Store,
};
use crate::EditingContext;
use std::{
    cell::{Cell, RefCell},
    mem::ManuallyDrop,
    ops::Range,
    panic::{self, AssertUnwindSafe},
    rc::Rc,
};
pub use windows::Win32::UI::TextServices::{IS_DEFAULT, IS_NUMBER, IS_PRIVATE};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_UNEXPECTED, RECT},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::TextServices::*,
    },
    core::{ComObject, GUID, Interface, Ref, Result, implement},
};

#[cfg(test)]
struct ClauseFixture;

#[cfg(test)]
impl Resolver for ClauseFixture {
    fn resolve(&self, atom: u32) -> Result<Option<TF_DISPLAYATTRIBUTE>> {
        let target = atom == TF_ATTR_TARGET_CONVERTED.0 as u32;
        if !target && atom != TF_ATTR_CONVERTED.0 as u32 {
            return Ok(None);
        }
        Ok(Some(TF_DISPLAYATTRIBUTE {
            bAttr: if target {
                TF_ATTR_TARGET_CONVERTED
            } else {
                TF_ATTR_CONVERTED
            },
            lsStyle: if target { TF_LS_SOLID } else { TF_LS_DOT },
            fBoldLine: target.into(),
            crLine: if target {
                // Magenta distinguishes the underline from an emoji font's own colors.
                TF_DA_COLOR {
                    r#type: TF_CT_COLORREF,
                    Anonymous: TF_DA_COLOR_0 {
                        cr: windows::Win32::Foundation::COLORREF(0x00ff_00ff),
                    },
                }
            } else {
                TF_DA_COLOR::default()
            },
            ..Default::default()
        }))
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Balanced with the successful CoInitializeEx on this same
        // thread, after all COM objects owned by the fixture have been released.
        unsafe { CoUninitialize() }
    }
}

/// A real TSF document attached to the supplied field for one continuous
/// focus interval. Construct it on a dedicated test thread and drop it there.
pub struct Document {
    keyboard: KeyboardPolicy,
    placement: Rc<Cell<((i32, i32), f32)>>,
    service_composition: Rc<RefCell<Option<ITfComposition>>>,
    context: ITfContext,
    store: ComObject<Store>,
    client_id: u32,
    _pushed: Pushed,
    _activated: Activated,
    _apartment: Apartment,
}

impl Document {
    /// Mount the field on a fresh document manager. The two activation flags
    /// prevent the fixture from activating a keyboard processor or switching layouts.
    pub fn attach(editing: &EditingContext) -> Result<Self> {
        Self::with_attributes(editing, Rc::new(DisplayAttributes::default()))
    }

    /// The test service defines its own target and converted attributes. It
    /// writes them through TSF, without registering a system-wide IME.
    #[cfg(test)]
    pub(crate) fn with_clause_fixture(editing: &EditingContext) -> Result<Self> {
        Self::with_attributes(editing, Rc::new(ClauseFixture))
    }

    fn with_attributes(editing: &EditingContext, attributes: Rc<dyn Resolver>) -> Result<Self> {
        let source = editing.text_store.as_ref().ok_or(TF_E_DISCONNECTED)?;
        let client = super::client::bind(source.clone(), editing.target.clone())?;
        // SAFETY: The guard balances both S_OK and S_FALSE. Apartment-bound
        // interfaces and callbacks are confined to this thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        let apartment = Apartment;
        // SAFETY: This is Windows' in-process TSF class and the projected
        // interface selects its own IID. All out storage lives through the call.
        let manager: ITfThreadMgrEx =
            unsafe { CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER) }?;
        let mut owner = 0;
        // SAFETY: owner receives the activation's client ID for this STA.
        unsafe {
            manager.ActivateEx(
                &mut owner,
                TF_TMAE_NOACTIVATETIP | TF_TMAE_NOACTIVATEKEYBOARDLAYOUT,
            )
        }?;
        let activated = Activated(manager);
        super::live::initialize_sentence_mode(&activated.0, owner)?;
        let placement = Rc::new(Cell::new(((0, 0), 1.0)));
        let store = ComObject::new(Store::new(
            client,
            attributes,
            Surface::Windowless(placement.clone()),
        )?);
        let (pushed, context) = Pushed::create(&activated.0, owner, Some(&store))?;
        let keyboard = KeyboardPolicy::attach(&context, owner, &store)?;
        // SAFETY: The pushed document and this private test client share the STA.
        let client_id = unsafe {
            activated.0.SetFocus(&pushed.document)?;
            // A stable private CLSID distinguishes the controlled service from
            // the document owner. It is never registered in the Windows registry.
            const SERVICE: GUID = GUID::from_u128(0xe83e65da_567c_4712_9973_b8d23a3ca0c9);
            activated.0.cast::<ITfClientId>()?.GetClientId(&SERVICE)?
        };
        Ok(Self {
            placement,
            keyboard,
            service_composition: Rc::default(),
            context,
            store,
            client_id,
            _pushed: pushed,
            _activated: activated,
            _apartment: apartment,
        })
    }

    /// Preflight an insertion directly on the ACP store without holding a lock.
    pub fn query_insert(&self, span: Range<i32>, length: u32) -> Result<Range<i32>> {
        let store = self.store.to_interface::<ITextStoreACP>();
        let (mut start, mut end) = (0, 0);
        // SAFETY: The two output slots live through this same-STA call.
        unsafe { store.QueryInsert(span.start, span.end, length, &mut start, &mut end) }?;
        Ok(start..end)
    }

    /// Deliver one independent Win32 character message to this document.
    pub fn character(&self, unit: u16) -> Result<()> {
        self.store
            .character(unit, || self.store.confirm(&self.context))
    }

    /// Notify TSF after a widget-originated text, selection or scope change.
    /// Windows tracks ranges in its own cache, including across service calls.
    pub fn field_changed(&self) -> Result<()> {
        self.store.field_changed()?;
        self.keyboard.sync(&self.context, &self.store)
    }

    /// Read the Japanese sentence-mode default on this isolated STA.
    pub fn phrase_prediction_enabled(&self) -> Result<bool> {
        let compartments = self._activated.0.cast::<ITfCompartmentMgr>()?;
        // SAFETY: The apartment guard outlives this thread manager and value.
        let mode = unsafe {
            compartments
                .GetCompartment(&GUID_COMPARTMENT_KEYBOARD_INPUTMODE_SENTENCE)?
                .GetValue()?
        };
        Ok(i32::try_from(&mode)? == TF_SENTENCEMODE_PHRASEPREDICT as i32)
    }

    /// Read the actual Windows compartment values after a sensitivity change.
    pub fn keyboard_compartments(&self) -> Result<[i32; 2]> {
        let manager = self.context.cast::<ITfCompartmentMgr>()?;
        let read = |id| {
            // SAFETY: The compartment and its copied VT_I4 belong to this STA.
            let value = unsafe { manager.GetCompartment(id)?.GetValue()? };
            i32::try_from(&value)
        };
        Ok([
            read(&GUID_COMPARTMENT_KEYBOARD_DISABLED)?,
            read(&GUID_COMPARTMENT_EMPTYCONTEXT)?,
        ])
    }

    /// Publish a new screen origin and DPI scale for the windowless view. The shape and
    /// scroll offset come from the retained widget's actual painted paragraph.
    pub fn layout_changed(&self, origin: (i32, i32), scale: f32) -> Result<bool> {
        if !scale.is_finite() || scale <= 0.0 {
            return Err(E_INVALIDARG.into());
        }
        self.placement.set((origin, scale));
        self.store.layout_changed()
    }

    /// Query the byte count a legacy text processor would receive for the
    /// current selection. Zero means the focused document declined the request.
    pub fn reconversion_size(&self) -> isize {
        self.store.ime_request(reconversion::Request::Selection(
            reconversion::Block::size_query(),
        ))
    }

    /// Read the bounded context length of an IMR_DOCUMENTFEED size query.
    pub fn document_feed_size(&self) -> isize {
        self.store.ime_request(reconversion::Request::Feed(
            reconversion::Block::size_query(),
        ))
    }

    /// The physical origin and line height returned to a legacy processor.
    pub fn character_position(&self, offset: u32) -> Option<(i32, i32, u32)> {
        use windows_sys::Win32::UI::Input::Ime::{IMECHARPOSITION, IMR_QUERYCHARPOSITION};
        let mut position = IMECHARPOSITION {
            dwSize: size_of::<IMECHARPOSITION>() as u32,
            dwCharPos: offset,
            ..Default::default()
        };
        // SAFETY: The record is exclusively borrowed for the synchronous reply.
        let request = unsafe {
            reconversion::Request::from_message(
                IMR_QUERYCHARPOSITION as usize,
                (&raw mut position) as isize,
            )
        }?;
        (self.store.ime_request(request) != 0).then_some((
            position.pt.x,
            position.pt.y,
            position.cLineHeight,
        ))
    }

    /// Ask the system to grant read access to this document.
    pub fn read<T: 'static>(
        &self,
        body: impl FnOnce(&Access<'_>) -> Result<T> + 'static,
    ) -> Result<T> {
        self.edit(TF_ES_READ, body)
    }

    /// Ask the system to grant write access to this document.
    pub fn write<T: 'static>(
        &self,
        body: impl FnOnce(&Access<'_>) -> Result<T> + 'static,
    ) -> Result<T> {
        self.edit(TF_ES_READWRITE, body)
    }

    /// Execute a controlled text-service callback with a Windows-issued edit
    /// cookie. Both HRESULTs matter. A successful request can deny the session.
    fn edit<T: 'static>(
        &self,
        mode: TF_CONTEXT_EDIT_CONTEXT_FLAGS,
        body: impl FnOnce(&Access<'_>) -> Result<T> + 'static,
    ) -> Result<T> {
        self.field_changed()?;
        let result = Rc::new(RefCell::new(None));
        let out = result.clone();
        let context = self.context.clone();
        let service_composition = self.service_composition.clone();
        let session: ITfEditSession = Session(RefCell::new(Some(Box::new(move |cookie| {
            let access = Access {
                context: &context,
                cookie,
                service_composition: &service_composition,
            };
            // A test assertion must never unwind through Windows' COM frames.
            let value = panic::catch_unwind(AssertUnwindSafe(|| body(&access)));
            let status = match &value {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) => Err(e.clone()),
                Err(_) => Err(E_UNEXPECTED.into()),
            };
            out.replace(Some(value));
            status
        }))))
        .into();
        // SAFETY: The session owns its callback, uses this thread's context,
        // and requests synchronous delivery. Windows calls DoEditSession.
        let hr = unsafe {
            self.context
                .RequestEditSession(self.client_id, &session, TF_ES_SYNC | mode)
        }?;
        let value = result.take();
        if let Some(Err(panic)) = value {
            panic::resume_unwind(panic)
        }
        hr.ok()?;
        value.and_then(|r| r.ok()).ok_or(E_UNEXPECTED)?
    }
}

#[implement(ITfCompositionSink)]
struct ServiceSink;

impl ITfCompositionSink_Impl for ServiceSink_Impl {
    fn OnCompositionTerminated(
        &self,
        _cookie: u32,
        _composition: Ref<ITfComposition>,
    ) -> Result<()> {
        Ok(())
    }
}

type Callback = Box<dyn FnOnce(u32) -> Result<()>>;
#[implement(ITfEditSession)]
struct Session(RefCell<Option<Callback>>);
impl ITfEditSession_Impl for Session_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        let body = self.0.take().ok_or(E_UNEXPECTED)?;
        body(ec)
    }
}

/// A service's view of an active edit session. All offsets are UTF-16 units.
pub struct Access<'a> {
    context: &'a ITfContext,
    cookie: u32,
    service_composition: &'a RefCell<Option<ITfComposition>>,
}

impl Access<'_> {
    fn range(&self, span: Range<i32>) -> Result<ITfRange> {
        let len = span
            .end
            .checked_sub(span.start)
            .filter(|n| *n >= 0)
            .ok_or(E_INVALIDARG)?;
        // SAFETY: Windows issued the cookie for this context and callback.
        let range = unsafe { self.context.GetStart(self.cookie) }?;
        // SAFETY: The range is on the active context. SetExtent positions
        // the service-owned range and does not change the editor selection.
        unsafe { range.cast::<ITfRangeACP>()?.SetExtent(span.start, len) }?;
        Ok(range)
    }

    /// Read the service-visible text, including preedit, in an independent range.
    pub fn text(&self, span: Range<i32>) -> Result<String> {
        let range = self.range(span)?;
        let mut text = Vec::new();
        // Read a bounded number of UTF-16 units per COM call. An invalid or
        // shortened extent must never allocate its untrusted requested length.
        let mut chunk = [0; 256];
        loop {
            let mut count = 0;
            // SAFETY: The slice owns its declared capacity. MoveStart advances
            // this service-owned range and leaves the field selection alone.
            unsafe { range.GetText(self.cookie, TF_TF_MOVESTART, &mut chunk, &mut count) }?;
            text.extend_from_slice(&chunk[..count as usize]);
            if (count as usize) < chunk.len() {
                break;
            }
        }
        String::from_utf16(&text).map_err(|_| TS_E_INVALIDPOS.into())
    }

    /// Query the document's input scope through the system's app-property
    /// interface, including the separate allocation returned by ITfInputScope.
    pub fn input_scope(&self) -> Result<InputScope> {
        use windows::{Win32::System::Com::CoTaskMemFree, core::IUnknown};
        // SAFETY: The range/property belong to the current context. TSF owns
        // the VARIANT reference, and the returned array is freed with its
        // matching COM allocator on every successful allocation.
        unsafe {
            let range = self.context.GetStart(self.cookie)?;
            let value = self
                .context
                .GetAppProperty(&GUID_PROP_INPUTSCOPE)?
                .GetValue(self.cookie, &range)?;
            let scope = IUnknown::try_from(&value)?.cast::<ITfInputScope>()?;
            let mut array = std::ptr::null_mut();
            let mut count = 0;
            scope.GetInputScopes(&mut array, &mut count)?;
            let result = if count == 1 && !array.is_null() {
                Ok(*array)
            } else {
                Err(E_UNEXPECTED.into())
            };
            CoTaskMemFree(Some(array.cast()));
            result
        }
    }

    /// Enumerate a field-wide input scope as a processor querying a range would.
    pub fn scope_ranges(&self, span: Range<i32>) -> Result<usize> {
        let span = self.range(span)?;
        // SAFETY: The property and range belong to this edit cookie's context.
        unsafe {
            let property = self.context.GetAppProperty(&GUID_PROP_INPUTSCOPE)?;
            let mut ranges = None;
            property.EnumRanges(self.cookie, &mut ranges, &span)?;
            let ranges = ranges.ok_or(E_UNEXPECTED)?;
            // The field has a single scope. A second result signals an
            // unexpected transition without asking an unbounded enumerator.
            let mut next = [None, None];
            let mut fetched = 0;
            ranges.Next(&mut next, &mut fetched)?;
            Ok(fetched as usize)
        }
    }

    /// Return the selected interval through the TSF context's default selection.
    pub fn selection(&self) -> Result<Range<i32>> {
        let mut selection = [TF_SELECTION::default()];
        let mut fetched = 0;
        // SAFETY: The single result slot is writable. GetSelection transfers
        // the range reference in its ABI structure, which we take exactly once.
        unsafe {
            self.context.GetSelection(
                self.cookie,
                TF_DEFAULT_SELECTION,
                &mut selection,
                &mut fetched,
            )
        }?;
        // SAFETY: Even a default slot contains a valid None. The ABI structure
        // does not release its own ManuallyDrop range.
        let range =
            unsafe { ManuallyDrop::take(&mut selection[0].range) }.ok_or(TS_E_NOSELECTION)?;
        let (mut anchor, mut length) = (0, 0);
        // SAFETY: Both results are caller-owned, and range belongs to this STA.
        unsafe {
            range
                .cast::<ITfRangeACP>()?
                .GetExtent(&mut anchor, &mut length)
        }?;
        Ok(anchor..anchor + length)
    }

    /// Replace the range even when the editor's caret is elsewhere.
    pub fn replace(&self, span: Range<i32>, value: &str) -> Result<()> {
        let range = self.range(span)?;
        let units: Vec<_> = value.encode_utf16().collect();
        // SAFETY: The UTF-16 slice lives for the call with the active cookie.
        unsafe { range.SetText(self.cookie, 0, &units) }
    }

    /// Place the service caret at a UTF-16 position, including after a
    /// replacement that the input method has just committed or erased.
    pub fn set_caret(&self, position: i32) -> Result<()> {
        self.set_selection(
            position..position,
            TF_SELECTIONSTYLE {
                ase: TF_AE_END,
                fInterimChar: false.into(),
            },
        )
    }

    /// Select a provisional character. Windows retains this flag across
    /// the property enumeration performed at the end of the grant.
    #[cfg(test)]
    pub(crate) fn select_interim(&self, span: Range<i32>) -> Result<()> {
        self.set_selection(
            span,
            TF_SELECTIONSTYLE {
                ase: TF_AE_NONE,
                fInterimChar: true.into(),
            },
        )
    }

    fn set_selection(&self, span: Range<i32>, style: TF_SELECTIONSTYLE) -> Result<()> {
        let mut selection = TF_SELECTION {
            range: ManuallyDrop::new(Some(self.range(span)?)),
            style,
        };
        // SAFETY: SetSelection borrows the range for this call. The SDK
        // structure has no destructor, so release our reference even on error.
        unsafe {
            let result = self
                .context
                .SetSelection(self.cookie, std::slice::from_ref(&selection));
            ManuallyDrop::drop(&mut selection.range);
            result
        }
    }

    /// Change only a range property, as an IME does on clause navigation.
    #[cfg(test)]
    pub(crate) fn decorate(&self, span: Range<i32>, target: bool) -> Result<()> {
        let atom = if target {
            TF_ATTR_TARGET_CONVERTED
        } else {
            TF_ATTR_CONVERTED
        };
        self.set_display_atom(span, atom.0)
    }

    /// Keep range identity independent of whether the fixture's resolver knows
    /// the provider. Windows stores the atom as a signed integer variant.
    #[cfg(test)]
    pub(crate) fn set_display_atom(&self, span: Range<i32>, atom: i32) -> Result<()> {
        use windows::Win32::System::Variant::VARIANT;
        let range = self.range(span)?;
        // SAFETY: The service owns this write cookie and both range and
        // property belong to its context. SetValue copies the atom.
        unsafe {
            self.context.GetProperty(&GUID_PROP_ATTRIBUTE)?.SetValue(
                self.cookie,
                &range,
                &VARIANT::from(atom),
            )
        }
    }

    /// Start a TSF composition on existing document text. The service decides
    /// what candidate to supply; the Windows context owns the composition range.
    pub fn start_composition(&self, span: Range<i32>) -> Result<()> {
        if self.service_composition.borrow().is_some() {
            return Err(E_UNEXPECTED.into());
        }
        let range = self.range(span)?;
        let sink: ITfCompositionSink = ServiceSink.into();
        let owner = self.context.cast::<ITfContextComposition>()?;
        // SAFETY: Both interfaces and the write cookie belong to this context.
        let composition = unsafe { owner.StartComposition(self.cookie, &range, &sink) }?;
        self.service_composition.replace(Some(composition));
        Ok(())
    }

    /// Confirm a prefix while leaving the trailing range under composition.
    pub fn move_composition_start(&self, at: i32) -> Result<()> {
        let composition = self
            .service_composition
            .borrow()
            .clone()
            .ok_or(E_UNEXPECTED)?;
        let range = self.range(at..at)?;
        // SAFETY: Both the range and the edit cookie belong to this context.
        unsafe { composition.ShiftStart(self.cookie, &range) }
    }

    /// End this service's composition in a write session of the same context.
    pub fn end_composition(&self) -> Result<()> {
        let composition = self
            .service_composition
            .borrow()
            .clone()
            .ok_or(E_UNEXPECTED)?;
        // SAFETY: The native object validates the write cookie for its context.
        unsafe { composition.EndComposition(self.cookie) }?;
        self.service_composition.take();
        Ok(())
    }

    /// Return the visible bounds of the control through TSF's active view.
    pub fn control_bounds(&self) -> Result<RECT> {
        // SAFETY: The view belongs to the context of this edit session.
        unsafe { self.context.GetActiveView()?.GetScreenExt() }
    }

    /// Ask TSF's real active view for the screen bounds and clipping flag.
    pub fn bounds(&self, span: Range<i32>) -> Result<(RECT, bool)> {
        let range = self.range(span)?;
        let (mut rect, mut clipped) = (RECT::default(), false.into());
        // SAFETY: The view and range share this session; outputs are writable.
        unsafe {
            self.context
                .GetActiveView()?
                .GetTextExt(self.cookie, &range, &mut rect, &mut clipped)
        }?;
        Ok((rect, clipped.as_bool()))
    }
}
