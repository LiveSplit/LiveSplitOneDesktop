//! Binds a focus-scoped retained field to a live Windows TSF document. The
//! window owns the host on its UI apartment. Service callbacks update the field
//! and wake the runner, which delivers changes through normal content dispatch.

use crate::{
    EditingContext, WakeHandle, diagnostics,
    platform::windowing::{
        RetainedTextService,
        win32::{
            event_loop::ComApartment,
            window::{NativeWindow, WeakNativeWindow, scale_factor},
        },
    },
    text::editor::{
        editing::{Token, retained::Model},
        native::{Edit, EditTarget},
    },
    tsf::{
        Activated, Pushed, attributes::DisplayAttributes, client, reconversion::Request,
        store::Store,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, RECT},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Variant::VARIANT,
        },
        UI::TextServices::*,
    },
    core::{ComObject, Error, Interface, Result},
};
use windows_sys::Win32::{
    Foundation::{POINT, RECT as SysRect},
    Graphics::Gdi::ClientToScreen,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::GetClientRect},
};

impl RetainedTextService for NativeWindow {
    fn sync(
        &self,
        editing: Option<&EditingContext>,
        geometry: Option<&NativeWindow>,
        wake: &WakeHandle,
    ) {
        self.text_store()
            .sync(HWND(self.hwnd()), editing, geometry, wake);
    }

    fn pending(&self) -> bool {
        self.text_store().pending()
    }

    fn drain(&self) -> Option<Edit> {
        self.text_store().drain()
    }

    fn finish(&self) {
        self.text_store().finish();
    }

    fn layout_changed(&self) {
        self.text_store().layout_changed();
    }
}

/// Shared by the HWND owner and its COM store. Teardown revokes access
/// before Windows can reuse the handle. Model changes wake the runner after
/// the service's edit has been projected into the field.
pub(crate) struct View {
    hwnd: HWND,
    geometry: Option<WeakNativeWindow>,
    live: Cell<bool>,
    pending: Cell<Option<bool>>,
    escape_ended: Cell<Option<i32>>,
    wake: WakeHandle,
}

impl View {
    pub(crate) fn edited(&self, composing: bool) {
        if self.live.get() && self.pending.replace(Some(composing)).is_none() {
            self.wake.wake();
        }
    }

    /// Microsoft Korean IME can commit its current syllable during message
    /// retrieval, then forward that same Escape as an ordinary window key.
    /// Correlate only that message. A later Escape belongs to the field.
    pub(crate) fn composition_ended(&self) {
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::{GetKeyState, VK_ESCAPE},
            WindowsAndMessaging::GetMessageTime,
        };
        // SAFETY: Both calls inspect the dispatching STA's current input.
        let escape = unsafe { (GetKeyState(i32::from(VK_ESCAPE)) < 0).then(|| GetMessageTime()) };
        self.escape_ended.set(escape);
    }

    fn revoke(&self) {
        self.live.set(false);
        self.pending.take();
    }

    pub(crate) fn handle(&self) -> Result<HWND> {
        self.live
            .get()
            .then_some(self.hwnd)
            .ok_or_else(|| TF_E_DISCONNECTED.into())
    }

    fn geometry_handle(&self) -> Result<HWND> {
        let hwnd = self.handle()?;
        match &self.geometry {
            Some(window) => Ok(HWND(window.upgrade().ok_or(TF_E_DISCONNECTED)?.hwnd())),
            None => Ok(hwnd),
        }
    }

    pub(crate) fn placement(&self) -> Result<((i32, i32), f32)> {
        let hwnd = self.geometry_handle()?;
        let mut origin = POINT::default();
        // SAFETY: The UI-thread host revokes this view before WM_DESTROY returns.
        let (ok, dpi) = unsafe { (ClientToScreen(hwnd.0, &mut origin), GetDpiForWindow(hwnd.0)) };
        if ok == 0 || dpi == 0 {
            return Err(E_FAIL.into());
        }
        Ok(((origin.x, origin.y), scale_factor(dpi) as f32))
    }

    pub(crate) fn bounds(&self) -> Result<RECT> {
        let ((x, y), _) = self.placement()?;
        let mut rect = SysRect::default();
        // SAFETY: placement verified this UI thread still owns the live HWND.
        if unsafe { GetClientRect(self.geometry_handle()?.0, &mut rect) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(RECT {
            left: x,
            top: y,
            right: x.saturating_add(rect.right),
            bottom: y.saturating_add(rect.bottom),
        })
    }
}

/// The view supplied at document creation. Only a test document can exist
/// without an HWND or supply its own screen transform.
pub(crate) enum Surface {
    Window(Rc<View>),
    #[cfg(any(test, feature = "test-support"))]
    Windowless(Rc<Cell<((i32, i32), f32)>>),
}

impl Surface {
    pub(crate) fn window(&self) -> Option<&View> {
        match self {
            Self::Window(view) => Some(view),
            #[cfg(any(test, feature = "test-support"))]
            Self::Windowless(_) => None,
        }
    }

    pub(crate) fn placement(&self) -> Result<((i32, i32), f32)> {
        match self {
            Self::Window(view) => view.placement(),
            #[cfg(any(test, feature = "test-support"))]
            Self::Windowless(placement) => Ok(placement.get()),
        }
    }
}

/// One activation per event-loop STA, shared by every live window. The
/// disabled document prevents non-editable controls from opening the default
/// compatibility IME. Drop contexts and deactivate before leaving COM.
pub(crate) struct ThreadManager {
    empty: Pushed,
    attributes: Rc<DisplayAttributes>,
    activation: Activated,
    owner: u32,
    _apartment: Rc<ComApartment>,
}

impl ThreadManager {
    pub(crate) fn new(apartment: Rc<ComApartment>) -> Result<Rc<Self>> {
        // SAFETY: The apartment guard owns COM initialization on this UI thread.
        let manager: ITfThreadMgrEx =
            unsafe { CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER) }?;
        // SAFETY: The activation is balanced by the guard on this thread.
        let owner = unsafe { manager.Activate() }?;
        let activation = Activated(manager);
        if let Err(error) = initialize_sentence_mode(&activation.0, owner) {
            // The thread can still supply editable documents when an input
            // service declines the optional default for Japanese conversion.
            diagnostics::report(format_args!(
                "[tsf] Setting the initial sentence mode failed: {error}"
            ));
        }
        let (empty, context) = Pushed::create(&activation.0, owner, None)?;
        set_keyboard_disabled(&context, owner, true)?;
        Ok(Rc::new(Self {
            empty,
            attributes: Rc::default(),
            activation,
            owner,
            _apartment: apartment,
        }))
    }
}

/// Japanese processors expect phrase prediction as their initial sentence
/// mode. Chromium sets this once on the thread, leaving later IME choices
/// intact. The setting is independent of the focused field's input scope.
pub(crate) fn initialize_sentence_mode(manager: &ITfThreadMgrEx, owner: u32) -> Result<()> {
    let compartments = manager.cast::<ITfCompartmentMgr>()?;
    // SAFETY: The thread manager and client ID belong to this STA. SetValue
    // copies the VT_I4 before returning.
    unsafe {
        compartments
            .GetCompartment(&GUID_COMPARTMENT_KEYBOARD_INPUTMODE_SENTENCE)?
            .SetValue(owner, &VARIANT::from(TF_SENTENCEMODE_PHRASEPREDICT as i32))
    }
}

/// Chromium uses both compartments for passwords and its empty input
/// context. The processor stays out of these fields; ordinary keyboard
/// messages still reach the control.
fn set_keyboard_disabled(context: &ITfContext, owner: u32, disabled: bool) -> Result<()> {
    let compartments = context.cast::<ITfCompartmentMgr>()?;
    let disabled = VARIANT::from(i32::from(disabled));
    for id in [
        GUID_COMPARTMENT_KEYBOARD_DISABLED,
        GUID_COMPARTMENT_EMPTYCONTEXT,
    ] {
        // SAFETY: All interfaces share this STA. SetValue copies the VT_I4.
        unsafe {
            compartments
                .GetCompartment(&id)?
                .SetValue(owner, &disabled)?
        };
    }
    Ok(())
}

/// A mounted field can change sensitivity without losing focus. Keep both
/// TSF compartments in step with the published, already-redacted document.
pub(crate) struct KeyboardPolicy {
    owner: u32,
    disabled: Cell<bool>,
}

impl KeyboardPolicy {
    pub(crate) fn attach(context: &ITfContext, owner: u32, store: &Store) -> Result<Self> {
        let policy = Self {
            owner,
            disabled: Cell::new(false),
        };
        policy.sync(context, store)?;
        Ok(policy)
    }

    pub(crate) fn sync(&self, context: &ITfContext, store: &Store) -> Result<()> {
        let private = store.private();
        if self.disabled.get() != private {
            set_keyboard_disabled(context, self.owner, private)?;
            self.disabled.set(private);
        }
        Ok(())
    }
}

struct Session {
    keyboard: KeyboardPolicy,
    token: Token,
    view: Rc<View>,
    store: ComObject<Store>,
    context: ITfContext,
    document: Pushed,
    manager: Rc<ThreadManager>,
}

impl Session {
    fn attach(
        manager: Rc<ThreadManager>,
        hwnd: HWND,
        token: Token,
        source: Rc<dyn Model>,
        geometry: Option<&NativeWindow>,
        wake: &WakeHandle,
    ) -> Result<Self> {
        let view = Rc::new(View {
            hwnd,
            geometry: geometry.map(NativeWindow::downgrade),
            live: Cell::new(true),
            pending: Cell::new(None),
            escape_ended: Cell::new(None),
            wake: wake.clone(),
        });
        let client = client::bind(source, token.clone())?;
        let store = ComObject::new(Store::new(
            client,
            manager.attributes.clone(),
            Surface::Window(view.clone()),
        )?);
        let (document, context) =
            Pushed::create(&manager.activation.0, manager.owner, Some(&store))?;
        let keyboard = KeyboardPolicy::attach(&context, manager.owner, &store)?;
        // SAFETY: This document and manager are live and on the same thread.
        unsafe { manager.activation.0.SetFocus(&document.document) }?;
        Ok(Self {
            keyboard,
            token,
            view,
            store,
            context,
            document,
            manager,
        })
    }

    fn finish(&self) -> Result<()> {
        self.store.confirm(&self.context)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.view.revoke();
        // SAFETY: Release focus only if this document still owns it. A later focus event
        // may already have handed this thread to another window or text service.
        unsafe {
            if self
                .manager
                .activation
                .0
                .GetFocus()
                .is_ok_and(|doc| doc == self.document.document)
                && let Err(e) = self
                    .manager
                    .activation
                    .0
                    .SetFocus(&self.manager.empty.document)
            {
                diagnostics::report(format_args!("[tsf] Restoring document focus failed: {e}"));
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Host {
    session: RefCell<Option<Rc<Session>>>,
    refused: RefCell<Option<Token>>,
    manager: Option<Rc<ThreadManager>>,
}

impl Host {
    pub(crate) fn new(manager: Option<Rc<ThreadManager>>) -> Self {
        Self {
            manager,
            ..Self::default()
        }
    }

    /// The HWND keeps a non-owning association. The host retains its
    /// manager and empty document through WM_DESTROY.
    pub(crate) fn associate(&self, hwnd: HWND, attach: bool) {
        let Some(manager) = &self.manager else { return };
        // SAFETY: The HWND and both document managers belong to this UI thread.
        // A successful first association has no previous document. windows-rs
        // represents that null interface as an empty Error with a success HRESULT.
        let result = unsafe {
            manager
                .activation
                .0
                .AssociateFocus(hwnd, attach.then_some(&manager.empty.document))
        };
        if let Err(e) = result
            && e.code().is_err()
        {
            diagnostics::report(format_args!(
                "[tsf] Updating window focus association failed: {e}"
            ));
        }
    }

    pub(crate) fn sync(
        &self,
        hwnd: HWND,
        editing: Option<&EditingContext>,
        geometry: Option<&NativeWindow>,
        wake: &WakeHandle,
    ) {
        let candidate = editing.and_then(|e| Some((&e.target, e.text_store.as_ref()?)));
        let current = self.session.borrow().clone();
        if let Some((token, _)) = candidate
            && let Some(s) = &current
            && s.token.matches(token)
        {
            let result = s
                .store
                .field_changed()
                .and_then(|()| s.keyboard.sync(&s.context, &s.store));
            match result {
                Ok(()) => return,
                // The application replaced a marked value or changed its
                // privacy while focused. Revoke the stale transaction and
                // attach the current field again with its fresh scope.
                Err(e) if e.code() == TF_E_DISCONNECTED => {}
                Err(e) => {
                    diagnostics::report(format_args!("[tsf] Publishing field change failed: {e}"));
                    return;
                }
            }
        }
        drop(current);
        self.detach();
        let Some((token, source)) = candidate else {
            self.refused.take();
            return;
        };
        if self
            .refused
            .borrow()
            .as_ref()
            .is_some_and(|old| old.matches(token))
        {
            return;
        }
        let Some(manager) = &self.manager else { return };
        match Session::attach(
            manager.clone(),
            hwnd,
            token.clone(),
            source.clone(),
            geometry,
            wake,
        ) {
            Ok(s) => {
                self.refused.take();
                self.session.replace(Some(Rc::new(s)));
            }
            Err(e) => {
                self.refused.replace(Some(token.clone()));
                diagnostics::report(format_args!(
                    "[tsf] Could not attach the focused text document: {e}"
                ));
            }
        }
    }

    pub(crate) fn detach(&self) {
        // A reentrant COM call can keep the session alive past WM_DESTROY.
        // Revoke its HWND immediately, before Windows can reuse the handle.
        if let Some(session) = self.session.take() {
            session.view.revoke();
            session.store.disconnect();
        }
    }

    pub(crate) fn owns_escape(&self) -> bool {
        let session = self.session.borrow();
        session.as_ref().is_some_and(|s| {
            let ended = s.view.escape_ended.take();
            // SAFETY: Called only on this window's dispatching STA.
            let now = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime() };
            s.store.composing() || ended == Some(now)
        })
    }

    pub(crate) fn character(&self, unit: u16) -> bool {
        let session = self.session.borrow().clone();
        let Some(s) = session else { return false };
        if let Err(e) = s.store.character(unit, || s.finish()) {
            diagnostics::report(format_args!("[tsf] Delivering character failed: {e}"));
        }
        true
    }

    pub(crate) fn ime_request(&self, request: Request<'_>) -> isize {
        let session = self.session.borrow().clone();
        session.map_or(0, |s| s.store.ime_request(request))
    }

    #[cfg(test)]
    pub(crate) fn active(&self) -> bool {
        self.session
            .borrow()
            .as_ref()
            .is_some_and(|s| s.token.is_live())
    }

    pub(crate) fn pending(&self) -> bool {
        self.session
            .borrow()
            .as_ref()
            .is_some_and(|s| s.view.pending.get().is_some())
    }

    pub(crate) fn drain(&self) -> Option<Edit> {
        let slot = self.session.borrow();
        let s = slot.as_ref()?;
        Some(Edit {
            target: EditTarget::Retained(s.token.clone()),
            value: None,
            command: None,
            composing: s.view.pending.take()?,
            composition_changed: false,
        })
    }

    pub(crate) fn finish(&self) {
        let session = self.session.borrow().clone();
        if let Some(s) = session
            && s.store.composing()
            && let Err(e) = s.finish()
        {
            diagnostics::report(format_args!("[tsf] Ending composition failed: {e}"));
        }
    }

    pub(crate) fn layout_changed(&self) {
        let session = self.session.borrow().clone();
        if let Some(s) = session
            && let Err(e) = s.store.layout_changed()
        {
            diagnostics::report(format_args!("[tsf] Publishing layout failed: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{WakeHandle, tsf::live::View};
    use std::{
        cell::Cell,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use windows::Win32::UI::{TextServices::TF_E_DISCONNECTED, WindowsAndMessaging::HWND_MESSAGE};

    #[test]
    fn native_wakes_coalesce_and_a_revoked_view_denies_access() {
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let view = View {
            // Only exercise the handle lease. No native call uses this sentinel.
            hwnd: HWND_MESSAGE,
            geometry: None,
            live: Cell::new(true),
            pending: Cell::new(None),
            escape_ended: Cell::new(None),
            wake: WakeHandle::from_callback(move || {
                count.fetch_add(1, Ordering::Relaxed);
            }),
        };

        view.edited(true);
        view.edited(false);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(view.pending.take(), Some(false));
        assert_eq!(view.handle().unwrap(), HWND_MESSAGE);

        view.edited(true);
        view.revoke();
        view.edited(false);
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(view.pending.get(), None);
        assert_eq!(view.handle().unwrap_err().code(), TF_E_DISCONNECTED);
    }
}
