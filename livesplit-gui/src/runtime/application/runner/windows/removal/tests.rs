//! Hermetic callback/lifetime traces of the production removal-completion helper.
//!
//! The actual registry and borrowed non-Clone payload own no native window or fake
//! Runner. Unlink observations verify both indices before focus policy runs; the
//! remaining effects record policy invocation rather than native focus/enablement. Local typed unwind checks leave the panic hook untouched.

use crate::runtime::application::{
    runner::windows::removal::*,
    windows::registry::{RegisteredWindow, WindowRegistry, storage::take},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
    ptr,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Unlink,
    RestoreFocus,
    Drop,
    Sync,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hook {
    BeforeFocus,
    RestoreFocus,
    Sync,
}

type Trace = RefCell<Vec<Effect>>;

struct RemovedValue<'a> {
    trace: &'a Trace,
    dropped: &'a Cell<bool>,
}

impl RegisteredWindow for Box<RemovedValue<'_>> {
    type NativeId = ();

    fn native_id(&self) {}
}

fn registered<'a>(value: Box<RemovedValue<'a>>) -> WindowRegistry<(), Box<RemovedValue<'a>>> {
    let mut registry = WindowRegistry::default();
    assert!(registry.insert((), value).is_ok());
    registry
}

fn observe_unlinked(registry: &WindowRegistry<(), Box<RemovedValue<'_>>>, trace: &Trace) {
    assert!(registry.get(&()).is_none());
    assert_eq!(registry.key_for_native(()), None);
    trace.borrow_mut().push(Effect::Unlink);
}

#[test]
fn taking_owner_closes_descendants_before_unpublishing_or_releasing_it() {
    let trace = Trace::default();
    let dropped = Cell::new(false);
    let mut windows = HashMap::from([(
        (),
        RemovedValue {
            trace: &trace,
            dropped: &dropped,
        },
    )]);
    let closed = Cell::new(false);
    let removed = take(&mut windows, &(), |_| {
        assert!(!dropped.get());
        closed.set(true);
    });
    assert!(closed.get());
    assert!(windows.is_empty());
    assert!(!dropped.get());
    drop(removed);
    assert!(dropped.get());

    assert!(
        take(&mut windows, &(), |_| panic!(
            "a missing owner has no descendants to close"
        ))
        .is_none()
    );
}

#[test]
fn failed_descendant_cleanup_keeps_owner_stored_and_alive() {
    let trace = Trace::default();
    let dropped = Cell::new(false);
    let mut windows = HashMap::from([(
        (),
        RemovedValue {
            trace: &trace,
            dropped: &dropped,
        },
    )]);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        take(&mut windows, &(), |_| {
            panic!("injected descendant cleanup failure")
        });
    }));
    assert!(outcome.is_err());
    assert!(windows.contains_key(&()));
    assert!(!dropped.get());
}

impl Drop for RemovedValue<'_> {
    fn drop(&mut self) {
        self.dropped.set(true);
        self.trace.borrow_mut().push(Effect::Drop);
    }
}

#[test]
fn present_window_unlinks_and_restores_focus_before_drop_and_modal_sync() {
    let trace = Trace::default();
    let dropped = Cell::new(false);
    let original = Box::new(RemovedValue {
        trace: &trace,
        dropped: &dropped,
    });
    // The pointee remains stable while the helper may move its owned Box. A stack
    // address would incorrectly constrain the permitted move of a WindowState.
    let identity: *const RemovedValue<'_> = original.as_ref();
    let mut receiver = registered(original);
    let removed = receiver.remove(&(), |_| {});

    finish(
        &mut receiver,
        removed,
        |registry, value| {
            observe_unlinked(registry, &trace);
            assert!(!dropped.get());
            assert!(ptr::eq(value.as_ref(), identity));
            trace.borrow_mut().push(Effect::RestoreFocus);
        },
        |_| {
            assert!(dropped.get());
            trace.borrow_mut().push(Effect::Sync);
        },
    );

    assert!(dropped.get());

    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Effect::Unlink,
            Effect::RestoreFocus,
            Effect::Drop,
            Effect::Sync
        ]
    );
}

#[test]
fn missing_window_only_syncs_modal_state() {
    let trace = Trace::default();
    let mut receiver = ();

    finish(
        &mut receiver,
        None::<()>,
        |_, _| trace.borrow_mut().push(Effect::RestoreFocus),
        |_| trace.borrow_mut().push(Effect::Sync),
    );

    assert_eq!(trace.borrow().as_slice(), &[Effect::Sync]);
}

fn assert_removal_unwind(hook: Hook) {
    let trace = Trace::default();
    let dropped = Cell::new(false);
    let original = Box::new(RemovedValue {
        trace: &trace,
        dropped: &dropped,
    });
    let identity: *const RemovedValue<'_> = original.as_ref();
    let mut receiver = registered(original);
    let removed = receiver.remove(&(), |_| {});
    let caught = catch_unwind(AssertUnwindSafe(|| {
        finish(
            &mut receiver,
            removed,
            |registry, value| {
                observe_unlinked(registry, &trace);
                assert!(!dropped.get());
                assert!(ptr::eq(value.as_ref(), identity));

                if hook == Hook::BeforeFocus {
                    panic_any(hook);
                }

                trace.borrow_mut().push(Effect::RestoreFocus);

                if hook == Hook::RestoreFocus {
                    panic_any(hook);
                }
            },
            |_| {
                assert!(dropped.get());
                trace.borrow_mut().push(Effect::Sync);

                if hook == Hook::Sync {
                    panic_any(hook);
                }
            },
        );
    }));
    let Err(payload) = caught else {
        panic!("the injected removal callback fault must unwind");
    };

    assert_eq!(payload.downcast_ref::<Hook>(), Some(&hook));
    assert!(dropped.get());

    match hook {
        Hook::BeforeFocus => assert_eq!(trace.borrow().as_slice(), &[Effect::Unlink, Effect::Drop]),
        Hook::RestoreFocus => assert_eq!(
            trace.borrow().as_slice(),
            &[Effect::Unlink, Effect::RestoreFocus, Effect::Drop]
        ),
        Hook::Sync => assert_eq!(
            trace.borrow().as_slice(),
            &[
                Effect::Unlink,
                Effect::RestoreFocus,
                Effect::Drop,
                Effect::Sync
            ]
        ),
    }
}

#[test]
fn pre_focus_unwind_drops_already_unlinked_window_without_focus_or_sync() {
    assert_removal_unwind(Hook::BeforeFocus);
}

#[test]
fn focus_unwind_drops_window_before_skipping_modal_sync() {
    assert_removal_unwind(Hook::RestoreFocus);
}

#[test]
fn sync_unwind_observes_window_already_dropped() {
    assert_removal_unwind(Hook::Sync);
}
