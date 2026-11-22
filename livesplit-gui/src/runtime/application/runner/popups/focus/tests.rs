//! Hermetic traces through the production deferred-focus protocol and predicate.
//!
//! Entries provide inert query data, not native windows or a second hierarchy
//! algorithm. Owned non-Clone updates expose release boundaries; vector release
//! traces check the Rust-side protocol/toolchain, not native teardown.
//! Each trace borrow ends within its callback. Fault injection is local and does
//! not replace the process panic hook or introduce shared/global state.

use crate::runtime::application::runner::popups::focus::*;
use Effect::{Apply, Check, Dropped, NativeFocus, OwnerFocus, Pointer, Queued, RootOf};
use Id::{Child, Missing, Other, Root};
use Tag::{First, Fresh, Replacement, Second, Skipped};
use std::{
    cell::RefCell,
    mem,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Id {
    Root,
    Child,
    Other,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Tag {
    First,
    Second,
    Replacement,
    Skipped,
    Fresh,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Dropped(Tag),
    Check(Id),
    Apply(Id),
    Queued(Id),
    OwnerFocus,
    RootOf(Id),
    NativeFocus(Id),
    Pointer(Id),
}

type Trace = RefCell<Vec<Effect>>;

struct Update<'a> {
    tag: Tag,
    trace: &'a Trace,
}

impl Drop for Update<'_> {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(Dropped(self.tag));
    }
}

fn update(tag: Tag, trace: &Trace) -> Update<'_> {
    Update { tag, trace }
}

#[test]
fn owned_snapshot_keeps_replacement_order_and_is_independent_of_live_cancellation() {
    let trace = Trace::default();
    let mut queue = DeferredPopupFocus::new();
    queue.defer(Root, update(First, &trace));
    queue.defer(Child, update(Second, &trace));
    queue.defer(Root, update(Replacement, &trace));
    let snapshot = queue.take_pending();
    assert!(queue.is_empty());
    queue.defer(Other, update(Fresh, &trace));
    // Cancelling a staged ID cannot reach back into the detached batch. Native
    // existence/interaction is still freshly decided when that batch resolves.
    queue.cancel(Root);

    snapshot.resolve(
        &mut &trace,
        |trace, id| {
            trace.borrow_mut().push(Check(id));
            id == Child
        },
        |trace, id, _update| trace.borrow_mut().push(Apply(id)),
    );

    assert_eq!(
        *trace.borrow(),
        [
            Dropped(First),
            Check(Child),
            Dropped(Second),
            Check(Root),
            Apply(Root),
            Dropped(Replacement),
        ]
    );

    assert!(
        queue
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Other, Fresh)])
    );

    queue.cancel(Other);
    assert!(queue.is_empty());
    assert_eq!(trace.borrow().last(), Some(&Dropped(Fresh)));
}

#[test]
fn owned_snapshot_observes_live_changes_and_leaves_callback_work_for_the_next_batch() {
    struct QueuedContext<'a> {
        trace: &'a Trace,
        interacting: Option<Id>,
        pending: DeferredPopupFocus<Id, Update<'a>>,
    }

    let trace = Trace::default();

    let mut context = QueuedContext {
        trace: &trace,
        interacting: None,
        pending: DeferredPopupFocus::new(),
    };

    context.pending.defer(Root, update(First, &trace));
    context.pending.defer(Child, update(Skipped, &trace));
    context.pending.defer(Other, update(Second, &trace));
    let snapshot = context.pending.take_pending();

    snapshot.resolve(
        &mut context,
        |context, id| {
            context.trace.borrow_mut().push(Check(id));
            context.interacting == Some(id)
        },
        |context, id, _update| {
            context.trace.borrow_mut().push(Apply(id));

            if id == Root {
                context.interacting = Some(Child);
                context.pending.defer(Missing, update(Fresh, context.trace));
                context.trace.borrow_mut().push(Queued(Missing));
            }
        },
    );

    assert_eq!(
        *trace.borrow(),
        [
            Check(Root),
            Apply(Root),
            Queued(Missing),
            Dropped(First),
            Check(Child),
            Dropped(Skipped),
            Check(Other),
            Apply(Other),
            Dropped(Second),
        ]
    );

    assert!(
        context
            .pending
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Missing, Fresh)])
    );

    trace.borrow_mut().clear();
    let snapshot = context.pending.take_pending();

    snapshot.resolve(
        &mut context,
        |context, id| {
            context.trace.borrow_mut().push(Check(id));
            false
        },
        |context, id, _update| context.trace.borrow_mut().push(Apply(id)),
    );

    assert_eq!(
        *trace.borrow(),
        [Check(Missing), Apply(Missing), Dropped(Fresh)]
    );

    assert!(context.pending.is_empty());
}

#[test]
fn deferral_replaces_all_matching_updates_at_the_tail() {
    let trace = Trace::default();
    let mut pending = vec![
        (Root, update(First, &trace)),
        (Other, update(Skipped, &trace)),
        (Root, update(Second, &trace)),
    ];
    let capacity = pending.capacity();

    defer(&mut pending, Root, update(Replacement, &trace));

    assert!(
        pending
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Other, Skipped), (Root, Replacement),])
    );

    assert_eq!(pending.capacity(), capacity);
    assert_eq!(*trace.borrow(), [Dropped(First), Dropped(Second)]);

    // Repeating a blur must replace the queued decision again, even after its
    // first replacement changed the relative processing order.
    defer(&mut pending, Root, update(Fresh, &trace));

    assert!(
        pending
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Other, Skipped), (Root, Fresh),])
    );

    assert_eq!(
        *trace.borrow(),
        [Dropped(First), Dropped(Second), Dropped(Replacement)],
    );
}

#[test]
fn cancellation_preserves_unrelated_order_and_capacity() {
    let trace = Trace::default();
    let mut pending = vec![
        (Child, update(First, &trace)),
        (Root, update(Second, &trace)),
        (Other, update(Skipped, &trace)),
        (Root, update(Replacement, &trace)),
    ];
    let capacity = pending.capacity();

    cancel(&mut pending, Missing);
    assert!(trace.borrow().is_empty());

    assert!(
        pending
            .iter()
            .map(|(id, _)| *id)
            .eq([Child, Root, Other, Root])
    );

    cancel(&mut pending, Root);

    assert!(
        pending
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Child, First), (Other, Skipped),])
    );

    assert_eq!(pending.capacity(), capacity);
    assert_eq!(*trace.borrow(), [Dropped(Second), Dropped(Replacement)]);

    cancel(&mut pending, Root);
    assert_eq!(*trace.borrow(), [Dropped(Second), Dropped(Replacement)]);
    assert_eq!(pending.capacity(), capacity);
    let mut empty: Vec<(Id, Update<'_>)> = Vec::new();
    cancel(&mut empty, Root);
    assert_eq!(empty.capacity(), 0);
}

#[test]
fn resolution_queries_and_applies_in_order_dropping_interacting_updates() {
    let trace = Trace::default();
    let pending = vec![
        (Root, update(First, &trace)),
        (Child, update(Skipped, &trace)),
        (Other, update(Second, &trace)),
    ];

    resolve(
        &mut &trace,
        pending,
        |trace, id| {
            trace.borrow_mut().push(Check(id));
            id == Child
        },
        |trace, id, _update| trace.borrow_mut().push(Apply(id)),
    );

    assert_eq!(
        *trace.borrow(),
        [
            Check(Root),
            Apply(Root),
            Dropped(First),
            Check(Child),
            Dropped(Skipped),
            Check(Other),
            Apply(Other),
            Dropped(Second),
        ],
    );
}

// Explicit receiver data permits fresh queries after apply without an ambient
// runner or overlapping RefCell borrows. It contains no duplicated resolution.
struct Context<'a> {
    trace: &'a Trace,
    interacting: Option<Id>,
    pending: Vec<(Id, Update<'a>)>,
}

fn check(context: &Context<'_>, id: Id) -> bool {
    context.trace.borrow_mut().push(Check(id));
    context.interacting == Some(id)
}

#[test]
fn resolution_observes_mutations_and_keeps_new_work_for_the_next_snapshot() {
    let trace = Trace::default();

    let mut context = Context {
        trace: &trace,
        interacting: None,
        pending: vec![
            (Root, update(First, &trace)),
            (Child, update(Skipped, &trace)),
            (Other, update(Second, &trace)),
        ],
    };

    let pending = mem::take(&mut context.pending);

    resolve(&mut context, pending, check, |context, id, _update| {
        context.trace.borrow_mut().push(Apply(id));

        if id == Root {
            context.interacting = Some(Child);
            defer(&mut context.pending, Missing, update(Fresh, context.trace));
            context.trace.borrow_mut().push(Queued(Missing));
        }
    });

    assert_eq!(
        *trace.borrow(),
        [
            Check(Root),
            Apply(Root),
            Queued(Missing),
            Dropped(First),
            Check(Child),
            Dropped(Skipped),
            Check(Other),
            Apply(Other),
            Dropped(Second),
        ],
    );

    assert!(
        context
            .pending
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Missing, Fresh)])
    );

    trace.borrow_mut().clear();
    let pending = mem::take(&mut context.pending);
    resolve(&mut context, pending, check, |context, id, _update| {
        context.trace.borrow_mut().push(Apply(id));
    });

    assert_eq!(
        *trace.borrow(),
        [Check(Missing), Apply(Missing), Dropped(Fresh)]
    );

    assert!(context.pending.is_empty());
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hook {
    Interaction,
    Apply,
}

fn assert_resolution_unwind(hook: Hook) {
    let trace = Trace::default();

    let mut context = Context {
        trace: &trace,
        interacting: None,
        pending: vec![
            (Root, update(First, &trace)),
            (Child, update(Second, &trace)),
            (Other, update(Skipped, &trace)),
        ],
    };

    let pending = mem::take(&mut context.pending);
    defer(&mut context.pending, Missing, update(Fresh, &trace));

    let result = catch_unwind(AssertUnwindSafe(|| {
        resolve(
            &mut context,
            pending,
            |context, id| {
                let interacting = check(context, id);

                if hook == Hook::Interaction {
                    panic_any(hook);
                }

                interacting
            },
            |context, id, _update| {
                context.trace.borrow_mut().push(Apply(id));
                panic_any(hook);
            },
        );
    }));
    let Err(payload) = result else {
        panic!("the injected resolution callback fault must unwind");
    };

    assert_eq!(payload.downcast_ref::<Hook>(), Some(&hook));

    let expected = match hook {
        Hook::Interaction => vec![
            Check(Root),
            Dropped(First),
            Dropped(Second),
            Dropped(Skipped),
        ],
        Hook::Apply => vec![
            Check(Root),
            Apply(Root),
            Dropped(First),
            Dropped(Second),
            Dropped(Skipped),
        ],
    };

    assert_eq!(*trace.borrow(), expected);

    assert!(
        context
            .pending
            .iter()
            .map(|(id, u)| (*id, u.tag))
            .eq([(Missing, Fresh)])
    );
}

#[test]
fn interaction_unwind_drops_the_snapshot_and_preserves_fresh_queued_work() {
    assert_resolution_unwind(Hook::Interaction);
}

#[test]
fn apply_unwind_drops_the_snapshot_and_preserves_fresh_queued_work() {
    assert_resolution_unwind(Hook::Apply);
}

struct Observation {
    id: Id,
    root: Option<Id>,
    native_focused: bool,
    pointer_present: bool,
}

fn interaction(
    trace: &Trace,
    root: Option<Id>,
    owner_focused: bool,
    entries: &[Observation],
) -> bool {
    has_interaction(
        root,
        || {
            trace.borrow_mut().push(OwnerFocus);
            owner_focused
        },
        entries,
        |entry| {
            trace.borrow_mut().push(RootOf(entry.id));
            entry.root
        },
        |entry| {
            trace.borrow_mut().push(NativeFocus(entry.id));
            entry.native_focused
        },
        |entry| {
            trace.borrow_mut().push(Pointer(entry.id));
            entry.pointer_present
        },
    )
}

#[test]
fn missing_root_skips_owner_and_entry_queries() {
    let trace = Trace::default();
    let entries = [Observation {
        id: Child,
        root: Some(Root),
        native_focused: true,
        pointer_present: true,
    }];
    assert!(!interaction(&trace, None, true, &entries));
    assert!(trace.borrow().is_empty());
}

#[test]
fn valid_root_with_no_entries_still_samples_owner_focus_once() {
    let trace = Trace::default();
    assert!(!interaction(&trace, Some(Root), true, &[]));
    assert_eq!(*trace.borrow(), [OwnerFocus]);
}

#[test]
fn interaction_truth_table_preserves_lazy_native_and_pointer_queries() {
    // Expected results and query sequences are explicit rather than derived from
    // the expression being tested. Owner focus alone never keeps a popup open.
    let cases: &[(bool, bool, bool, bool, &[Effect])] = &[
        (
            false,
            false,
            false,
            false,
            &[OwnerFocus, RootOf(Child), NativeFocus(Child)],
        ),
        (
            false,
            false,
            true,
            false,
            &[OwnerFocus, RootOf(Child), NativeFocus(Child)],
        ),
        (
            false,
            true,
            false,
            true,
            &[OwnerFocus, RootOf(Child), NativeFocus(Child)],
        ),
        (
            false,
            true,
            true,
            true,
            &[OwnerFocus, RootOf(Child), NativeFocus(Child)],
        ),
        (
            true,
            false,
            false,
            false,
            &[
                OwnerFocus,
                RootOf(Child),
                NativeFocus(Child),
                Pointer(Child),
            ],
        ),
        (
            true,
            false,
            true,
            true,
            &[
                OwnerFocus,
                RootOf(Child),
                NativeFocus(Child),
                Pointer(Child),
            ],
        ),
        (
            true,
            true,
            false,
            true,
            &[OwnerFocus, RootOf(Child), NativeFocus(Child)],
        ),
        (
            true,
            true,
            true,
            true,
            &[OwnerFocus, RootOf(Child), NativeFocus(Child)],
        ),
    ];

    for &(owner, native, pointer, expected, effects) in cases {
        let trace = Trace::default();
        let entries = [Observation {
            id: Child,
            root: Some(Root),
            native_focused: native,
            pointer_present: pointer,
        }];
        assert_eq!(interaction(&trace, Some(Root), owner, &entries), expected);
        assert_eq!(trace.borrow().as_slice(), effects);
    }
}

#[test]
fn unrelated_roots_skip_focus_queries_and_interaction_stops_the_scan() {
    let trace = Trace::default();
    let entries = [
        Observation {
            id: Other,
            root: Some(Other),
            native_focused: true,
            pointer_present: true,
        },
        Observation {
            id: Missing,
            root: None,
            native_focused: true,
            pointer_present: true,
        },
        Observation {
            id: Child,
            root: Some(Root),
            native_focused: true,
            pointer_present: true,
        },
        Observation {
            id: Root,
            root: Some(Root),
            native_focused: true,
            pointer_present: true,
        },
    ];
    assert!(!interaction(&trace, Some(Root), true, &entries[..2]));

    assert_eq!(
        *trace.borrow(),
        [OwnerFocus, RootOf(Other), RootOf(Missing)]
    );

    trace.borrow_mut().clear();
    assert!(interaction(&trace, Some(Root), true, &entries));

    assert_eq!(
        *trace.borrow(),
        [
            OwnerFocus,
            RootOf(Other),
            RootOf(Missing),
            RootOf(Child),
            NativeFocus(Child)
        ],
    );
}

#[test]
fn resolution_distinguishes_internal_transfer_owner_pointer_and_external_blur() {
    let trace = Trace::default();
    // Successive snapshots model observations at distinct drain boundaries, not
    // synthetic native focus events. These values do not assert that a particular
    // platform delivers those events or uses native popup focus.
    let cases: &[(bool, bool, bool, &[Effect])] = &[
        (
            false,
            true,
            false,
            &[
                Check(Root),
                OwnerFocus,
                RootOf(Child),
                NativeFocus(Child),
                Dropped(First),
            ],
        ),
        (
            true,
            false,
            true,
            &[
                Check(Root),
                OwnerFocus,
                RootOf(Child),
                NativeFocus(Child),
                Pointer(Child),
                Dropped(First),
            ],
        ),
        (
            false,
            false,
            true,
            &[
                Check(Root),
                OwnerFocus,
                RootOf(Child),
                NativeFocus(Child),
                Apply(Root),
                Dropped(First),
            ],
        ),
    ];

    for &(owner, native, pointer, expected) in cases {
        trace.borrow_mut().clear();
        let entries = [Observation {
            id: Child,
            root: Some(Root),
            native_focused: native,
            pointer_present: pointer,
        }];
        let mut pending = Vec::new();
        defer(&mut pending, Root, update(First, &trace));

        resolve(
            &mut &trace,
            pending,
            |trace, id| {
                trace.borrow_mut().push(Check(id));
                interaction(trace, Some(Root), owner, &entries)
            },
            |trace, id, _update| trace.borrow_mut().push(Apply(id)),
        );

        assert_eq!(trace.borrow().as_slice(), expected);
    }
}
