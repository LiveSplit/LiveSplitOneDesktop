//! Handoff between a retained toggle and a platform switch control.
//!
//! A toggle publishes its track geometry and value after each successful paint.
//! A platform host places one native switch over that track and reports user
//! activation back through the toggle's shared [`Slot`]. The runner delivers
//! that click as an input event before the next frame, and the toggle applies
//! it as its own state change, so messages, accessibility and keyboard
//! operation keep a single owner (the widget), and applications synchronize
//! control-bound state as after any other input.
//!
//! This module owns only the data crossing that boundary. It does not create
//! native views, and native callbacks must never borrow the widget tree; they
//! only write to a slot and request a redraw.

use crate::{graphics::Rect, widgets::Event};
use std::{
    cell::{Cell, RefCell},
    fmt, ptr,
    rc::Rc,
};

/// Switch tracks collected from one successfully rendered widget tree.
/// The runtime owns this scratch buffer and applies it after the traversal.
#[doc(hidden)]
#[derive(Default)]
pub struct Frame(RefCell<Vec<Candidate>>);

impl Frame {
    pub(crate) fn push(&self, candidate: Candidate) {
        self.0.borrow_mut().push(candidate);
    }

    pub(crate) fn projections(&mut self) -> &mut Vec<Candidate> {
        self.0.get_mut()
    }
}

/// The presentation pass after a painted frame, handed to window content.
///
/// Content forwards [`Self::event`] to its root widget and ignores the result:
/// the pass only collects geometry, carries no input and must not trigger any
/// application synchronization, which would otherwise run on every paint.
#[derive(Clone, Copy)]
pub struct NativeSwitches<'a>(pub(crate) &'a Frame);

impl<'a> NativeSwitches<'a> {
    /// The event that lets each painted toggle publish its track.
    pub fn event(self) -> crate::widgets::Event<'a> {
        crate::widgets::Event::PresentNativeSwitches(self.0)
    }
}

/// Which toggle a native switch click belongs to, by its slot's identity.
///
/// Only compared, never dereferenced: a toggle checks whether the click is its
/// own. The slot stays alive while the event is delivered, so its address
/// cannot be reused by another toggle meanwhile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NativeSwitch(*const Slot);

impl NativeSwitch {
    /// A click that belongs to no toggle. Applications use it in tests of their
    /// own synchronization after `Event::NativeSwitchActivated`; no toggle
    /// reacts to it.
    #[doc(hidden)]
    pub const fn unowned() -> Self {
        Self(ptr::null())
    }

    pub(crate) fn for_slot(slot: &Rc<Slot>) -> Self {
        Self(Rc::as_ptr(slot))
    }

    pub(crate) fn is(self, slot: &Rc<Slot>) -> bool {
        ptr::eq(self.0, Rc::as_ptr(slot))
    }
}

impl fmt::Debug for NativeSwitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeSwitch")
    }
}

/// Deliver every pending native click, one event per click, oldest slot
/// first as `next` yields them.
///
/// Delivering them one at a time lets the caller run the application's whole
/// synchronization after each, so two switches changed before delivery are
/// both committed. A click its toggle did not take (the toggle dropped or left
/// the tree meanwhile) is discarded, so every slot is visited once.
pub(crate) fn deliver_activations(
    mut next: impl FnMut() -> Option<Rc<Slot>>,
    mut dispatch: impl FnMut(Event<'_>),
) {
    while let Some(slot) = next() {
        dispatch(Event::NativeSwitchActivated(NativeSwitch::for_slot(&slot)));
        slot.take_activation();
    }
}

/// Where a painted toggle's track sits, in logical window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    pub(crate) track: Rect,
    /// The final visible clip of the toggle. A native switch is clipped to it
    /// so it never draws over content outside its scroll area.
    pub(crate) viewport: Rect,
    pub(crate) on: bool,
}

#[cfg_attr(
    not(target_os = "macos"),
    allow(
        dead_code,
        reason = "only the AppKit switch host reads published tracks"
    )
)]
#[derive(Clone)]
pub(crate) struct Candidate {
    pub(crate) geometry: Geometry,
    pub(crate) slot: Rc<Slot>,
}

/// Shared state between one toggle and its native switch, on the UI thread.
///
/// The toggle owns the only strong reference. Hosts hold it weakly, so a
/// dropped toggle retires its switch at the next presentation.
#[derive(Default)]
pub(crate) struct Slot {
    mounted: Cell<bool>,
    activation: Cell<Option<bool>>,
}

impl Slot {
    /// Whether a native switch currently draws this toggle's track.
    pub(crate) fn is_mounted(&self) -> bool {
        self.mounted.get()
    }

    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "only the AppKit switch host mounts switches")
    )]
    pub(crate) fn set_mounted(&self, mounted: bool) {
        self.mounted.set(mounted);
    }

    /// Record the value the user chose on the native switch. A later
    /// activation before the toggle applies it replaces the earlier one.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(
            dead_code,
            reason = "only the AppKit switch host reports native clicks"
        )
    )]
    pub(crate) fn activate(&self, on: bool) {
        self.activation.set(Some(on));
    }

    /// Whether a native click awaits the toggle.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(
            dead_code,
            reason = "only the AppKit switch host checks for pending clicks"
        )
    )]
    pub(crate) fn has_activation(&self) -> bool {
        self.activation.get().is_some()
    }

    pub(crate) fn take_activation(&self) -> Option<bool> {
        self.activation.take()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        switch::{NativeSwitch, Slot, deliver_activations},
        widgets::Event,
    };
    use std::rc::Rc;

    #[test]
    fn pending_clicks_are_delivered_one_event_each_and_never_twice() {
        let first = Rc::new(Slot::default());
        let second = Rc::new(Slot::default());
        // A toggle that left the tree: nobody takes its click.
        let orphan = Rc::new(Slot::default());
        first.activate(true);
        second.activate(false);
        orphan.activate(true);

        let slots = [first.clone(), second.clone(), orphan.clone()];
        let mut delivered = Vec::new();
        deliver_activations(
            || slots.iter().find(|slot| slot.has_activation()).cloned(),
            |event| {
                let Event::NativeSwitchActivated(switch) = event else {
                    panic!("only activations are delivered");
                };
                // Each event addresses exactly one slot, so the application
                // can synchronize after every single change.
                let owners = [&first, &second]
                    .into_iter()
                    .filter(|slot| switch.is(slot))
                    .collect::<Vec<_>>();
                assert!(owners.len() <= 1);
                if let Some(owner) = owners.first() {
                    delivered.push(owner.take_activation());
                }
            },
        );

        assert_eq!(delivered, [Some(true), Some(false)]);
        assert!(slots.iter().all(|slot| !slot.has_activation()));
        assert!(!NativeSwitch::unowned().is(&first));
    }
}
