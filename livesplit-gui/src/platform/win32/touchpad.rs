//! Precision touchpad scrolling through DirectManipulation.
//!
//! Windows sends a precision touchpad's two-finger pan to ordinary windows as
//! `WM_MOUSEWHEEL` messages. Those deltas are already accelerated by the
//! system (a quick flick can jump hundreds of pixels in one message) and carry
//! only a short inertia tail after the fingers lift, so scrolling with them
//! is far too fast and barely glides. Browsers instead take the gesture over
//! with DirectManipulation, which pans content with the fingers and continues
//! with the system's fling. This module does the same, following Chromium's
//! and Blender's implementations:
//!
//! - Each window gets a viewport with manual updates. The viewport moves
//!   nothing on screen; only its content transform is read.
//! - `DM_POINTERHITTEST` starts every touchpad input sequence. A touchpad
//!   pointer is handed to the viewport with `SetContact`, after which Windows
//!   sends no wheel messages for that gesture.
//! - While a gesture or its inertia runs, a window timer calls the update
//!   manager's `Update`, which reports content changes to the event handler.
//! - Changes of the content translation become wheel events with a pixel
//!   delta in physical pixels and the touchpad as their source. The content
//!   moves the way it should scroll, matching `MouseScrollDelta`'s sign
//!   convention, and follows the user's scrolling direction setting.
//! - A whole flick, including its inertia, is one gesture: `Started` with the
//!   first movement, `Moved` until the viewport is ready again, then `Ended`.
//!   Afterwards the content transform is reset for the next gesture.
//!
//! Mouse wheels are unaffected: they never produce `DM_POINTERHITTEST`, and
//! the viewport only receives the contacts given to it.
//!
//! Callbacks run synchronously on the window's thread, inside the native
//! calls made here. They only record what happened; the window procedure
//! delivers the resulting events after those calls return, so no handler code
//! runs while DirectManipulation is on the stack.
//!
//! Ported from the CryZe winit fork's Windows backend (commit 4b1a5088 of
//! https://github.com/CryZe/winit, `winit-win32/src/touchpad.rs`), which is
//! licensed under the Apache License, Version 2.0, where it was written for
//! this project and verified on a precision touchpad, but never published.
//! Changes: events use the GUI's input types and name the touchpad as their
//! source, and failures are reported through the GUI's diagnostics.

use crate::{
    diagnostics,
    interaction::events::{MouseScrollDelta, ScrollSource, TouchPhase},
    platform::{win32::event_loop::ComApartment, windowing::WindowEvent},
};
use dpi::PhysicalPosition;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    mem,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::DirectManipulation::{
            DIRECTMANIPULATION_CONFIGURATION_INTERACTION, DIRECTMANIPULATION_CONFIGURATION_RAILS_X,
            DIRECTMANIPULATION_CONFIGURATION_RAILS_Y,
            DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_INERTIA,
            DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_X,
            DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_Y, DIRECTMANIPULATION_ENABLED,
            DIRECTMANIPULATION_READY, DIRECTMANIPULATION_STATUS,
            DIRECTMANIPULATION_VIEWPORT_OPTIONS_MANUALUPDATE, DirectManipulationManager,
            IDirectManipulationContent, IDirectManipulationManager,
            IDirectManipulationUpdateManager, IDirectManipulationViewport,
            IDirectManipulationViewportEventHandler, IDirectManipulationViewportEventHandler_Impl,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{Ref, Result, implement},
};
use windows_sys::Win32::UI::{
    Input::Pointer::GetPointerType,
    WindowsAndMessaging::{
        KillTimer, POINTER_INPUT_TYPE, PT_TOUCHPAD, SetTimer, USER_TIMER_MINIMUM,
    },
};

/// The `WM_TIMER` identifier of the update pump. Window timers are per
/// window, and the backend sets no others, so any value works; this one
/// spells "DMan".
pub(crate) const UPDATE_TIMER_ID: usize = 0x444d_616e;

/// Side length, in physical pixels, of the viewport and of the rectangle the
/// content resets to. The viewport is never shown; it only has to be larger
/// than any single flick so the content never reaches its edge, as in
/// Blender's implementation.
const VIEWPORT_SIZE: f32 = 10_000.0;

/// Translation changes below this many physical pixels are not reported, so
/// the update pump does not send empty events while the content is at rest.
const MIN_DELTA: f32 = 1e-3;

/// How long the pump keeps running after a contact while the viewport stays
/// ready. The viewport only starts running once the fingers move, so stopping
/// at the first ready status would miss the gesture; a touch that never moves
/// still must not pump forever.
const CONTACT_GRACE: Duration = Duration::from_millis(500);

/// One scroll recorded by the event handler, delivered after the native call
/// that produced it returns.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scroll {
    delta: (f32, f32),
    phase: TouchPhase,
}

impl Scroll {
    fn event(self) -> WindowEvent {
        let (x, y) = self.delta;
        WindowEvent::MouseWheel {
            delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::from(x), f64::from(y))),
            phase: self.phase,
            source: ScrollSource::Touchpad,
        }
    }
}

#[derive(Default)]
struct State {
    status: Cell<DIRECTMANIPULATION_STATUS>,
    /// The content translation already reported in the current gesture.
    reported: Cell<(f32, f32)>,
    in_gesture: Cell<bool>,
    /// The viewport left the ready status since the last contact.
    became_active: Cell<bool>,
    /// A gesture ended and the content transform has to return to identity.
    needs_reset: Cell<bool>,
    scrolls: RefCell<Vec<Scroll>>,
}

/// Whether a viewport in `status` is at rest. Ready follows a manipulation;
/// Enabled is the status before the first one, which a contact that never
/// becomes a manipulation may leave the viewport in. Treating only Ready as
/// rest would keep the update pump running forever after such a contact.
fn is_resting(status: DIRECTMANIPULATION_STATUS) -> bool {
    status == DIRECTMANIPULATION_READY || status == DIRECTMANIPULATION_ENABLED
}

impl State {
    /// Record a viewport status change. Coming to rest follows both a gesture
    /// without inertia and the end of a fling, so it ends the current
    /// gesture.
    fn status_changed(&self, current: DIRECTMANIPULATION_STATUS) {
        self.status.set(current);

        if !is_resting(current) {
            self.became_active.set(true);
            return;
        }

        if self.in_gesture.replace(false) {
            self.scrolls.borrow_mut().push(Scroll {
                delta: (0.0, 0.0),
                phase: TouchPhase::Ended,
            });
        }

        if self.reported.get() != (0.0, 0.0) {
            self.needs_reset.set(true);
        }
    }

    /// Record the content's new translation, in physical pixels from where
    /// the gesture started, as a scroll by the change since the last report.
    fn content_moved(&self, translation: (f32, f32)) {
        let reported = self.reported.get();
        let delta = (translation.0 - reported.0, translation.1 - reported.1);

        if delta.0.abs() < MIN_DELTA && delta.1.abs() < MIN_DELTA {
            return;
        }

        self.reported.set(translation);
        let phase = if self.in_gesture.replace(true) {
            TouchPhase::Moved
        } else {
            TouchPhase::Started
        };
        self.scrolls.borrow_mut().push(Scroll { delta, phase });
    }

    /// The scrolls recorded since the last call, in order. The borrow ends
    /// before the caller delivers them: delivering may run a handler that
    /// enters a modal loop, where the next update pump records more.
    fn take_scrolls(&self) -> Vec<Scroll> {
        mem::take(&mut *self.scrolls.borrow_mut())
    }

    /// Deliver the scrolls recorded since the last call, in order, without
    /// holding a borrow of the recording across `deliver`.
    fn deliver_scrolls(&self, deliver: &dyn Fn(WindowEvent)) {
        let scrolls = self.take_scrolls();

        for scroll in scrolls {
            deliver(scroll.event());
        }
    }

    /// Whether the content transform has to return to identity, consuming
    /// the request. The translation counts as reported from then on, so the
    /// content update the reset causes produces no event.
    fn take_reset(&self) -> bool {
        let reset = self.needs_reset.replace(false);

        if reset {
            self.reported.set((0.0, 0.0));
        }

        reset
    }
}

#[implement(IDirectManipulationViewportEventHandler)]
struct Handler(Rc<State>);

impl IDirectManipulationViewportEventHandler_Impl for Handler_Impl {
    fn OnViewportStatusChanged(
        &self,
        _viewport: Ref<IDirectManipulationViewport>,
        current: DIRECTMANIPULATION_STATUS,
        _previous: DIRECTMANIPULATION_STATUS,
    ) -> Result<()> {
        self.0.status_changed(current);
        Ok(())
    }

    fn OnViewportUpdated(&self, _viewport: Ref<IDirectManipulationViewport>) -> Result<()> {
        Ok(())
    }

    fn OnContentUpdated(
        &self,
        _viewport: Ref<IDirectManipulationViewport>,
        content: Ref<IDirectManipulationContent>,
    ) -> Result<()> {
        let Some(content) = content.as_ref() else {
            return Ok(());
        };

        // An affine 2D matrix: scale and skew in the first four entries, the
        // translation in the last two.
        let mut transform = [0.0f32; 6];
        // SAFETY: The array has the six components DirectManipulation writes.
        unsafe { content.GetContentTransform(&mut transform)? };
        self.0.content_moved((transform[4], transform[5]));
        Ok(())
    }
}

/// A window's DirectManipulation viewport for precision touchpad scrolling.
/// Owned by the window's state; [`Touchpad::destroy`] must run while the
/// window still exists (`WM_DESTROY`), on the window's thread.
pub(crate) struct Touchpad {
    hwnd: HWND,
    manager: IDirectManipulationManager,
    updates: IDirectManipulationUpdateManager,
    viewport: IDirectManipulationViewport,
    cookie: Cell<Option<u32>>,
    pumping: Cell<bool>,
    contact_at: Cell<Option<Instant>>,
    destroyed: Cell<bool>,
    state: Rc<State>,
    /// Keeps the thread's COM apartment while the interfaces above are
    /// alive. Declared last, so it is dropped after them.
    _apartment: Rc<ComApartment>,
}

impl Touchpad {
    /// Set up touchpad scrolling for `hwnd`, or None (after reporting why)
    /// where DirectManipulation is unavailable; the window then keeps the
    /// system's wheel messages for touchpads. `apartment` is this thread's
    /// single-threaded COM apartment, kept until the viewport is released.
    pub(crate) fn new(hwnd: *mut c_void, apartment: Rc<ComApartment>) -> Option<Self> {
        Self::create(HWND(hwnd), apartment)
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "[touchpad] Precision touchpad scrolling is unavailable: {error}"
                ));
            })
            .ok()
    }

    fn create(hwnd: HWND, apartment: Rc<ComApartment>) -> Result<Self> {
        let state = Rc::new(State::default());
        state.status.set(DIRECTMANIPULATION_READY);
        let handler: IDirectManipulationViewportEventHandler = Handler(state.clone()).into();

        // SAFETY: COM is initialized on this thread, and the window outlives
        // these objects: `destroy` runs from `WM_DESTROY`.
        unsafe {
            let manager: IDirectManipulationManager =
                CoCreateInstance(&DirectManipulationManager, None, CLSCTX_INPROC_SERVER)?;
            let updates = manager.GetUpdateManager()?;
            let viewport: IDirectManipulationViewport = manager.CreateViewport(None, hwnd)?;
            let touchpad = Self {
                hwnd,
                manager,
                updates,
                viewport,
                cookie: Cell::new(None),
                pumping: Cell::new(false),
                contact_at: Cell::new(None),
                destroyed: Cell::new(false),
                state,
                _apartment: apartment,
            };

            touchpad.viewport.ActivateConfiguration(
                DIRECTMANIPULATION_CONFIGURATION_INTERACTION
                    | DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_X
                    | DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_Y
                    | DIRECTMANIPULATION_CONFIGURATION_TRANSLATION_INERTIA
                    | DIRECTMANIPULATION_CONFIGURATION_RAILS_X
                    | DIRECTMANIPULATION_CONFIGURATION_RAILS_Y,
            )?;
            // Without manual updates DirectManipulation would also take over
            // other input; this viewport only serves the contacts handed to it.
            touchpad
                .viewport
                .SetViewportOptions(DIRECTMANIPULATION_VIEWPORT_OPTIONS_MANUALUPDATE)?;
            let size = VIEWPORT_SIZE as i32;
            touchpad.viewport.SetViewportRect(&RECT {
                left: 0,
                top: 0,
                right: size,
                bottom: size,
            })?;
            touchpad.cookie.set(Some(
                touchpad.viewport.AddEventHandler(Some(hwnd), &handler)?,
            ));
            touchpad.manager.Activate(hwnd)?;
            touchpad.viewport.Enable()?;
            Ok(touchpad)
        }
    }

    /// Handle `DM_POINTERHITTEST`: hand a touchpad contact to the viewport
    /// and start pumping updates, delivering what that reported. Returns
    /// whether the message was handled; other pointer types keep their
    /// default processing.
    pub(crate) fn pointer_hit_test(&self, wparam: usize, deliver: &dyn Fn(WindowEvent)) -> bool {
        if self.destroyed.get() {
            return false;
        }

        // GET_POINTERID_WPARAM: the pointer identifier is the low word.
        let pointer_id = (wparam & 0xffff) as u32;
        let mut pointer_type: POINTER_INPUT_TYPE = 0;

        // SAFETY: The out parameter is a valid local.
        if unsafe { GetPointerType(pointer_id, &mut pointer_type) } == 0
            || pointer_type != PT_TOUCHPAD
        {
            return false;
        }

        // SAFETY: The identifier came from this input sequence's hit test.
        if let Err(error) = unsafe { self.viewport.SetContact(pointer_id) } {
            diagnostics::report(format_args!(
                "[touchpad] DirectManipulation did not take the touchpad contact: {error}"
            ));
            return false;
        }

        self.state.became_active.set(false);
        self.contact_at.set(Some(Instant::now()));
        self.start_pump();
        self.state.deliver_scrolls(deliver);
        true
    }

    /// Handle the update pump's `WM_TIMER`: advance DirectManipulation one
    /// step, deliver what it reported, stop pumping once the viewport is
    /// ready again, and reset the content after a finished gesture.
    pub(crate) fn pump(&self, deliver: &dyn Fn(WindowEvent)) {
        if self.destroyed.get() {
            return;
        }

        // SAFETY: The update manager belongs to this window's manager. No
        // frame info lets DirectManipulation use the current time.
        if let Err(error) = unsafe { self.updates.Update(None) } {
            diagnostics::report(format_args!(
                "[touchpad] DirectManipulation update failed: {error}"
            ));
        }

        self.state.deliver_scrolls(deliver);

        let settled = is_resting(self.state.status.get()) && !self.state.in_gesture.get();
        let contact_pending = !self.state.became_active.get()
            && self
                .contact_at
                .get()
                .is_some_and(|at| at.elapsed() < CONTACT_GRACE);

        if settled && !contact_pending {
            self.reset();
            self.contact_at.set(None);
            self.stop_pump();
        }
    }

    /// Return the content transform to identity after a gesture, so the next
    /// one starts from the middle of the unbounded content again.
    fn reset(&self) {
        if !self.state.take_reset() {
            return;
        }

        // SAFETY: A plain, unanimated viewport move.
        if let Err(error) = unsafe {
            self.viewport
                .ZoomToRect(0.0, 0.0, VIEWPORT_SIZE, VIEWPORT_SIZE, false)
        } {
            diagnostics::report(format_args!(
                "[touchpad] Cannot reset the DirectManipulation content: {error}"
            ));
        }
    }

    fn start_pump(&self) {
        if self.pumping.replace(true) {
            return;
        }

        // Window timers fire at the system timer resolution (about 64 Hz).
        // DirectManipulation computes positions from the current time, so a
        // coarser pump only samples the same motion less often.
        // SAFETY: The window is alive; `stop_pump` and `destroy` kill the
        // timer.
        if unsafe { SetTimer(self.hwnd.0, UPDATE_TIMER_ID, USER_TIMER_MINIMUM, None) } == 0 {
            self.pumping.set(false);
            diagnostics::report(format_args!(
                "[touchpad] Cannot start the DirectManipulation update timer: {}",
                std::io::Error::last_os_error()
            ));
        }
    }

    fn stop_pump(&self) {
        if self.pumping.replace(false) {
            // SAFETY: The window is alive and owns this timer. Killing a
            // timer that already fired its last message cannot fail in a way
            // that matters: no further message arrives either way.
            unsafe { KillTimer(self.hwnd.0, UPDATE_TIMER_ID) };
        }
    }

    /// Release the viewport before the window goes away. Safe to repeat.
    pub(crate) fn destroy(&self) {
        if self.destroyed.replace(true) {
            return;
        }

        self.stop_pump();

        // SAFETY: Teardown in reverse order of setup, while the window still
        // exists, on its thread.
        let results = unsafe {
            [
                self.cookie
                    .take()
                    .map_or(Ok(()), |cookie| self.viewport.RemoveEventHandler(cookie)),
                self.viewport.Disable(),
                self.manager.Deactivate(self.hwnd),
                self.viewport.Abandon(),
            ]
        };

        // Nothing can be done about a failure here; COM releases what is
        // left with the last reference.
        for error in results.into_iter().filter_map(|result| result.err()) {
            diagnostics::report(format_args!(
                "[touchpad] Cannot tear down DirectManipulation cleanly: {error}"
            ));
        }
    }
}

impl Drop for Touchpad {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::DirectManipulation::{
        DIRECTMANIPULATION_INERTIA, DIRECTMANIPULATION_RUNNING,
    };

    #[test]
    fn delivering_scrolls_holds_no_borrow_a_reentrant_update_needs() {
        let state = State::default();
        state.status_changed(DIRECTMANIPULATION_RUNNING);
        state.content_moved((0.0, 5.0));
        let delivered = Cell::new(0);

        // A handler entering a modal loop runs the update pump again, which
        // records further scrolls while the first ones are delivered.
        state.deliver_scrolls(&|_| {
            delivered.set(delivered.get() + 1);
            state.content_moved((0.0, 9.0));
        });

        assert_eq!(delivered.get(), 1);
        assert_eq!(scrolls(&state), [((0.0, 4.0), TouchPhase::Moved)]);
    }

    #[test]
    fn a_contact_left_enabled_comes_to_rest() {
        let state = State::default();
        // A touch that never becomes a manipulation.
        state.status_changed(DIRECTMANIPULATION_ENABLED);

        assert!(is_resting(state.status.get()));
        assert!(!state.became_active.get());
        assert!(scrolls(&state).is_empty());
    }

    fn scrolls(state: &State) -> Vec<((f32, f32), TouchPhase)> {
        state
            .scrolls
            .take()
            .into_iter()
            .map(|scroll| (scroll.delta, scroll.phase))
            .collect()
    }

    #[test]
    fn a_flick_with_inertia_is_one_gesture_of_translation_changes() {
        let state = State::default();
        state.status_changed(DIRECTMANIPULATION_RUNNING);
        state.content_moved((0.0, -10.0));
        state.content_moved((0.0, -25.5));
        // The fling continues the same gesture.
        state.status_changed(DIRECTMANIPULATION_INERTIA);
        state.content_moved((0.0, -30.0));
        state.status_changed(DIRECTMANIPULATION_READY);

        assert_eq!(
            scrolls(&state),
            [
                ((0.0, -10.0), TouchPhase::Started),
                ((0.0, -15.5), TouchPhase::Moved),
                ((0.0, -4.5), TouchPhase::Moved),
                ((0.0, 0.0), TouchPhase::Ended),
            ]
        );
    }

    #[test]
    fn unchanged_translations_send_nothing() {
        let state = State::default();
        state.status_changed(DIRECTMANIPULATION_RUNNING);
        state.content_moved((0.0, 0.0));
        state.content_moved((5.0, 0.0));
        state.content_moved((5.0, 0.0));

        assert_eq!(scrolls(&state), [((5.0, 0.0), TouchPhase::Started)]);
    }

    #[test]
    fn the_reset_after_a_gesture_sends_nothing_and_the_next_gesture_starts_afresh() {
        let state = State::default();
        state.status_changed(DIRECTMANIPULATION_RUNNING);
        state.content_moved((0.0, 40.0));
        state.status_changed(DIRECTMANIPULATION_READY);
        let _ = scrolls(&state);

        assert!(state.take_reset());
        assert!(!state.take_reset(), "one reset per gesture");
        // The reset moves the content back to the origin.
        state.content_moved((0.0, 0.0));
        assert!(scrolls(&state).is_empty());

        state.status_changed(DIRECTMANIPULATION_RUNNING);
        state.content_moved((0.0, 12.0));
        assert_eq!(scrolls(&state), [((0.0, 12.0), TouchPhase::Started)]);
    }

    #[test]
    fn a_touch_without_movement_ends_no_gesture_and_needs_no_reset() {
        let state = State::default();
        state.status_changed(DIRECTMANIPULATION_RUNNING);
        state.status_changed(DIRECTMANIPULATION_READY);

        assert!(scrolls(&state).is_empty());
        assert!(!state.take_reset());
        assert!(state.became_active.get());
    }

    #[test]
    fn touchpad_scrolls_are_pixel_deltas_from_the_touchpad() {
        let scroll = Scroll {
            delta: (1.5, -2.0),
            phase: TouchPhase::Moved,
        };

        assert_eq!(
            scroll.event(),
            WindowEvent::MouseWheel {
                delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(1.5, -2.0)),
                phase: TouchPhase::Moved,
                source: ScrollSource::Touchpad,
            }
        );
    }
}
