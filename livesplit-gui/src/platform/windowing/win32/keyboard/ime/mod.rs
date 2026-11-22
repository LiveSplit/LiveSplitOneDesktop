//! Input-method sessions: compositions as `Ime` events, and the runner's
//! requests to start and stop them.
//!
//! [`ImeSession`] is one window's input-method state. The runner enables a
//! session while a text input has focus (`request`); the window procedure
//! hands it the IMM messages (`handle`), which become `Ime` events, and key
//! assembly asks it which key presses the composition owns
//! (`owns_key`). The input method draws nothing itself: the composition
//! window is hidden and text inputs draw the preedit, while the candidate
//! list follows the caret area the runner supplies.
//!
//! The message handling follows winit's Windows backend (`winit-win32`
//! `event_loop.rs` and `window.rs` at revision 10a1fdb of
//! https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), licensed under the Apache
//! License, Version 2.0, including the fork's handling of keys owned by a
//! composition. The content hint is not used: IMM32 cannot carry it (Windows
//! signals private input through a Text Services Framework input scope,
//! which this backend does not implement), and winit did not use it either.
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

mod context;
mod ownership;

use crate::{
    diagnostics,
    interaction::events::{ElementState, Ime},
    platform::windowing::{
        ImeArea, ImeRequest, ImeRequestError, WindowEvent,
        win32::event_loop::failure_run::FailureRun,
    },
};
use context::{AssociationRefused, ImeContext, Unplaced};
use ownership::{ImeKeyState, PressedKeys};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::Ime::{GCS_COMPSTR, GCS_RESULTSTR, ISC_SHOWUICOMPOSITIONWINDOW},
        WindowsAndMessaging::{
            DefWindowProcW, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT,
            WM_IME_STARTCOMPOSITION,
        },
    },
};

/// Where a window's composition stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Composition {
    /// No composition runs.
    Inactive,
    /// A composition started, but shows no text (or just committed).
    Started,
    /// The composition shows preedit text.
    Preedit,
}

/// One window's input-method session. Only used on the UI thread.
pub(crate) struct ImeSession {
    /// Whether the runner enabled the session (a text input has focus).
    enabled: Cell<bool>,
    /// The caret area last requested, in logical pixels; reapplied when a
    /// composition starts.
    area: Cell<Option<ImeArea>>,
    composition: Cell<Composition>,
    keys: RefCell<ImeKeyState>,
    /// Placing the input method's windows runs on every caret move, so a
    /// lasting refusal is reported once until a placement succeeds again,
    /// instead of on every key typed.
    placement_failures: FailureRun,
    /// Changes whether the window may use the input method: Windows' IMM
    /// outside tests. A seam so tests can refuse the change whether or not
    /// the machine running them has an input method.
    associate: Associate,
}

/// Lets a window use the input method (`true`) or not.
type Associate = fn(HWND, bool) -> Result<(), AssociationRefused>;

impl Default for ImeSession {
    fn default() -> Self {
        Self::with_association(context::set_allowed)
    }
}

/// Keep a new window from composing until the runner enables a session:
/// windows start associated with the thread's input method.
pub(crate) fn disallow(hwnd: HWND) {
    // The window still works; the input method may only compose in it before
    // a text input asks for it, so this is reported rather than failing the
    // window's creation.
    if let Err(error) = context::set_allowed(hwnd, false) {
        diagnostics::report(format_args!(
            "[ime] Cannot keep a new window from composing: {error}"
        ));
    }
}

impl ImeSession {
    fn with_association(associate: Associate) -> Self {
        Self {
            enabled: Cell::new(false),
            area: Cell::new(None),
            composition: Cell::new(Composition::Inactive),
            keys: RefCell::new(ImeKeyState::default()),
            placement_failures: FailureRun::default(),
            associate,
        }
    }

    /// Whether the composition shows preedit text, which makes key presses
    /// its own. Read before assembling a key: assembly can reenter the window
    /// procedure, which may end the composition.
    pub(crate) fn has_preedit(&self) -> bool {
        self.composition.get() == Composition::Preedit
    }

    /// Whether a key press or release belongs to the composition rather than
    /// the application; see `ownership`.
    pub(crate) fn owns_key(
        &self,
        vkey: u16,
        scancode: u8,
        extended: bool,
        state: ElementState,
        composing: bool,
        is_repeat: bool,
    ) -> bool {
        self.keys
            .borrow_mut()
            .filter_key(vkey, scancode, extended, state, composing, is_repeat)
    }

    /// Forget key ownership when focus moves: releases may never arrive.
    pub(crate) fn clear_keys(&self) {
        self.keys.borrow_mut().clear();
    }

    /// Apply the runner's request for `hwnd`. The session state is recorded
    /// before calling IMM, which may synchronously reenter the window
    /// procedure while activating a context.
    pub(crate) fn request(
        &self,
        hwnd: HWND,
        request: ImeRequest,
        scale_factor: f64,
    ) -> Result<(), ImeRequestError> {
        match request {
            ImeRequest::Enable { area, .. } => {
                if self.enabled.replace(true) {
                    return Err(ImeRequestError::AlreadyEnabled);
                }

                self.area.set(Some(area));

                // Without the association no composition can start, so the
                // session is not enabled after all, and the runner learns it
                // instead of believing the input method is available.
                if let Err(error) = (self.associate)(hwnd, true) {
                    self.enabled.set(false);
                    self.area.set(None);
                    return Err(association_failed(error));
                }
            }
            ImeRequest::Update { area, .. } => {
                if !self.enabled.get() {
                    return Err(ImeRequestError::NotEnabled);
                }

                self.area.set(Some(area));
            }
            ImeRequest::Disable => {
                // Disabling is always accepted, as winit did, so the runner
                // can end a session whose state it lost track of.
                self.enabled.set(false);
                self.area.set(None);

                // The session is over either way, but the input method may
                // still compose in the window, so the runner must not treat
                // it as disabled (it then keeps native text editing off).
                return (self.associate)(hwnd, false).map_err(association_failed);
            }
        }

        // A reentrant request may have changed the area; place the input
        // method at the latest one.
        if let Some(area) = self.area.get() {
            self.place(hwnd, area, scale_factor);
        }

        Ok(())
    }

    /// Translate an input-method message for `hwnd`. None leaves it to
    /// Windows' default processing.
    pub(crate) fn handle(
        &self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        scale_factor: f64,
        deliver: &dyn Fn(WindowEvent),
    ) -> Option<LRESULT> {
        let deliver_ime = |event| deliver(WindowEvent::Ime(event));

        match message {
            WM_IME_STARTCOMPOSITION => {
                if self.enabled.get() {
                    // Microsoft's Japanese IME was observed to reset the
                    // candidate placement after an input-language switch, so
                    // the first candidates opened at the screen edge. A new
                    // composition does not invalidate the requested caret
                    // area; restore it before any event is delivered.
                    // https://learn.microsoft.com/windows/win32/intl/wm-ime-startcomposition
                    if let Some(area) = self.area.get() {
                        self.place(hwnd, area, scale_factor);
                    }

                    self.composition.set(Composition::Started);
                    let held = PressedKeys::capture();

                    if let Err(error) = &held {
                        diagnostics::report(format_args!(
                            "[ime] Cannot read the keys held when composition started: {error}"
                        ));
                    }

                    self.keys.borrow_mut().begin_composition(held.ok());
                    deliver_ime(Ime::Enabled);
                }

                None
            }
            WM_IME_COMPOSITION => {
                // The Korean IME sends a composition update after ending the
                // composition, so updates outside one are ignored.
                if self.enabled.get() && self.composition.get() != Composition::Inactive {
                    let context = ImeContext::current(hwnd);

                    // No flags: the composition was cleared.
                    if lparam == 0 {
                        deliver_ime(Ime::Preedit(String::new(), None));
                    }

                    // Some input methods (Google Japanese Input, ATOK) report
                    // a result and the next composition in one message, so
                    // the result goes first.
                    if lparam as u32 & GCS_RESULTSTR != 0
                        && let Some(text) = context.result()
                    {
                        self.composition.set(Composition::Started);
                        deliver_ime(Ime::Preedit(String::new(), None));
                        deliver_ime(Ime::Commit(text));
                    }

                    if lparam as u32 & GCS_COMPSTR != 0
                        && let Some((text, range)) = context.composition()
                    {
                        self.composition.set(Composition::Preedit);
                        deliver_ime(Ime::Preedit(text, range));
                    }
                }

                // Default processing would draw the composition itself; text
                // inputs draw it instead.
                Some(0)
            }
            WM_IME_ENDCOMPOSITION => {
                if self.enabled.get() || self.composition.get() != Composition::Inactive {
                    // The Korean IME forwards the Escape that cancels a
                    // composition after ending it. Capture the held keys
                    // before any callback can move focus, so that press stays
                    // with the composition.
                    let held = PressedKeys::capture();

                    if let Err(error) = &held {
                        diagnostics::report(format_args!(
                            "[ime] Cannot read the keys held when composition ended: {error}"
                        ));
                    }

                    self.keys.borrow_mut().end_composition(held.ok());

                    // The Korean IME may end a composition without reporting
                    // its result first; commit it here.
                    if self.composition.get() == Composition::Preedit
                        && let Some(text) = ImeContext::current(hwnd).result()
                    {
                        deliver_ime(Ime::Preedit(String::new(), None));
                        deliver_ime(Ime::Commit(text));
                    }

                    self.composition.set(Composition::Inactive);
                    deliver_ime(Ime::Disabled);
                }

                None
            }
            WM_IME_SETCONTEXT => {
                // Hide the input method's own composition window; text
                // inputs draw the preedit. Other parts of its interface (the
                // candidate list) stay.
                let lparam = lparam & !(ISC_SHOWUICOMPOSITIONWINDOW as LPARAM);

                // SAFETY: Default processing for this thread's own window,
                // with the visibility flags adjusted.
                Some(unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
            }
            _ => None,
        }
    }

    /// Place the input method's windows at the caret `area`. The input
    /// method keeps working with its windows where they were, so a refusal
    /// is reported rather than failing the request.
    fn place(&self, hwnd: HWND, area: ImeArea, scale_factor: f64) {
        let placed = ImeContext::current(hwnd).set_cursor_area(area, scale_factor);

        if let Some(unplaced) = self.placement_to_report(placed) {
            diagnostics::report(format_args!(
                "[ime] Cannot place the input method's windows at the caret: {unplaced}"
            ));
        }
    }

    /// The placement refusal to report, if `placed` starts a run of them.
    fn placement_to_report(&self, placed: Result<(), Unplaced>) -> Option<Unplaced> {
        match placed {
            Ok(()) => {
                self.placement_failures.succeeded();
                None
            }
            Err(unplaced) => self.placement_failures.failed().then_some(unplaced),
        }
    }
}

#[cfg(test)]
impl ImeSession {
    /// Start a composition showing preedit text, as `WM_IME_STARTCOMPOSITION`
    /// and the first composition update do, with no key held, for key
    /// assembly tests without an input method.
    #[track_caller]
    pub(crate) fn begin_composition_for_test(&self) {
        self.composition.set(Composition::Preedit);
        self.keys
            .borrow_mut()
            .begin_composition(Some(PressedKeys::default()));
    }

    /// End the composition, as `WM_IME_ENDCOMPOSITION` does, with no key
    /// held.
    #[track_caller]
    pub(crate) fn end_composition_for_test(&self) {
        self.keys
            .borrow_mut()
            .end_composition(Some(PressedKeys::default()));
        self.composition.set(Composition::Inactive);
    }
}

/// The refusal reported when Windows does not change whether a window may use
/// the input method.
fn association_failed(error: AssociationRefused) -> ImeRequestError {
    ImeRequestError::Other(error.to_string())
}

#[cfg(test)]
mod tests {
    use crate::{interaction::events::ImeHint, platform::windowing::win32::keyboard::ime::*};
    use dpi::{LogicalPosition, LogicalSize};
    use std::{assert_matches, ptr};

    const AREA: ImeArea = (LogicalPosition::new(1.0, 2.0), LogicalSize::new(3.0, 4.0));

    fn enable() -> ImeRequest {
        ImeRequest::Enable {
            hint: ImeHint::empty(),
            area: AREA,
            surrounding: Default::default(),
        }
    }

    fn refuse(_: HWND, allowed: bool) -> Result<(), AssociationRefused> {
        Err(AssociationRefused { allowed })
    }

    /// Lets windows use the input method but refuses to take it away again.
    fn refuse_dissociation(_: HWND, allowed: bool) -> Result<(), AssociationRefused> {
        if allowed {
            Ok(())
        } else {
            Err(AssociationRefused { allowed })
        }
    }

    #[test]
    fn enabling_fails_and_stays_disabled_when_windows_refuses_the_input_method() {
        let session = ImeSession::with_association(refuse);

        let enabled = session.request(ptr::null_mut(), enable(), 1.0);

        assert_matches!(enabled, Err(ImeRequestError::Other(_)));
        assert!(!session.enabled.get());
        assert_eq!(session.area.get(), None);

        // The refusal did not leave the session believing it is enabled, so
        // the runner may ask again.
        let retried = session.request(ptr::null_mut(), enable(), 1.0);
        assert_matches!(retried, Err(ImeRequestError::Other(_)));
    }

    #[test]
    fn disabling_an_enabled_session_ends_it_even_when_windows_refuses() {
        let session = ImeSession::with_association(refuse_dissociation);

        // No window, so there is no context to place the caret area in.
        let enabled = session.request(ptr::null_mut(), enable(), 1.0);
        assert!(enabled.is_ok());
        assert!(session.enabled.get());

        let disabled = session.request(ptr::null_mut(), ImeRequest::Disable, 1.0);

        // The runner learns the input method may still compose, but the
        // session itself is over and can be enabled again.
        assert_matches!(disabled, Err(ImeRequestError::Other(_)));
        assert!(!session.enabled.get());
        assert_eq!(session.area.get(), None);
        assert!(session.request(ptr::null_mut(), enable(), 1.0).is_ok());
    }

    #[test]
    fn lasting_placement_refusals_are_reported_once_until_one_succeeds() {
        let session = ImeSession::default();

        assert_eq!(
            session.placement_to_report(Err(Unplaced::Candidates)),
            Some(Unplaced::Candidates)
        );
        // Every caret move places again; a refusal that lasts is told once.
        assert_eq!(session.placement_to_report(Err(Unplaced::Candidates)), None);
        assert_eq!(session.placement_to_report(Err(Unplaced::Both)), None);

        assert_eq!(session.placement_to_report(Ok(())), None);
        assert_eq!(
            session.placement_to_report(Err(Unplaced::Composition)),
            Some(Unplaced::Composition)
        );
    }
}
