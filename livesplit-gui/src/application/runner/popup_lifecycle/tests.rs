//! Hermetic normal-close traces using the production collection protocol.
//!
//! Entries carry inert identities/owner links and borrow a local trace; they do
//! not emulate native windows, popup content, resources or a second traversal.
//! Callback fault injection and catch_unwind remain local to these tests. Owned
//! entry/update Drop events check Rust protocol ordering, not native parent safety.

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind, panic_any},
};

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Id {
    Owner,
    Root,
    Child,
    Grandchild,
    Sibling,
    SecondRoot,
    SecondChild,
    Unrelated,
    OtherOwner,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hook {
    ChildClosed,
    BeforeClose,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Pruned(Id),
    // Notification payload order is surviving parent, then removed child.
    Notified(Id, Id),
    BeforeClose(Id),
    Dropped(Id),
}

use Effect::{BeforeClose, Dropped, Notified, Pruned};
use Id::{
    Child, Grandchild, Missing, OtherOwner, Owner, Root, SecondChild, SecondRoot, Sibling,
    Unrelated,
};

type Trace = RefCell<Vec<Effect>>;

// These entries are intentionally non-Clone. Borrowed traces have no global state,
// reference cycle or required 'static lifetime; every borrow ends within one hook.
struct Entry<'a> {
    id: Id,
    owner: Id,
    fault: Option<Hook>,
    trace: &'a Trace,
}

impl ClosingPopup for Entry<'_> {
    type Id = Id;

    fn id(&self) -> Id {
        self.id
    }

    fn owner_id(&self) -> Id {
        self.owner
    }

    fn child_closed(&mut self, child: &Self) {
        self.trace.borrow_mut().push(Notified(self.id, child.id));
        if self.fault == Some(Hook::ChildClosed) {
            panic_any(Hook::ChildClosed);
        }
    }

    fn before_close(&self) {
        self.trace.borrow_mut().push(BeforeClose(self.id));
        if self.fault == Some(Hook::BeforeClose) {
            panic_any(Hook::BeforeClose);
        }
    }
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(Dropped(self.id));
    }
}

struct Pending<'a> {
    id: Id,
    trace: &'a Trace,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.trace.borrow_mut().push(Pruned(self.id));
    }
}

fn popup(id: Id, owner: Id, trace: &Trace) -> Entry<'_> {
    Entry {
        id,
        owner,
        fault: None,
        trace,
    }
}

fn pending(id: Id, trace: &Trace) -> (Id, Box<Pending<'_>>) {
    (id, Box::new(Pending { id, trace }))
}

#[test]
fn subtree_closes_descendants_before_ancestors() {
    let trace = Trace::default();
    // Sibling precedes Child in the live vector, while Grandchild precedes its
    // own parent. The expected order must come from traversal, not enum sorting
    // or a pre-collected reverse traversal of the vector.
    let mut popups = vec![
        popup(Unrelated, OtherOwner, &trace),
        popup(Root, Owner, &trace),
        popup(Sibling, Root, &trace),
        popup(Grandchild, Child, &trace),
        popup(Child, Root, &trace),
    ];
    let mut updates = vec![
        pending(Grandchild, &trace),
        pending(Unrelated, &trace),
        pending(Root, &trace),
        pending(Child, &trace),
        pending(Sibling, &trace),
    ];
    remove_subtree(&mut popups, &mut updates, Root);
    assert!(popups.iter().map(|popup| popup.id).eq([Unrelated]));
    assert!(updates.iter().map(|(id, _)| *id).eq([Unrelated]));
    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Pruned(Sibling),
            Notified(Root, Sibling),
            BeforeClose(Sibling),
            Dropped(Sibling),
            Pruned(Grandchild),
            Notified(Child, Grandchild),
            BeforeClose(Grandchild),
            Dropped(Grandchild),
            Pruned(Child),
            Notified(Root, Child),
            BeforeClose(Child),
            Dropped(Child),
            Pruned(Root),
            BeforeClose(Root),
            Dropped(Root),
        ],
    );
}

#[test]
fn removing_leaf_prunes_pending_before_notifying_and_closing() {
    let trace = Trace::default();
    let mut popups = vec![
        popup(Root, Owner, &trace),
        popup(Child, Root, &trace),
        popup(Sibling, Root, &trace),
    ];
    let mut updates = vec![
        pending(Child, &trace),
        pending(Root, &trace),
        pending(Child, &trace),
        pending(Sibling, &trace),
    ];
    let kept_identity: *const Pending<'_> = updates[1].1.as_ref();
    remove_by_id(&mut popups, &mut updates, Child);
    assert!(popups.iter().map(|popup| popup.id).eq([Root, Sibling]));
    assert!(updates.iter().map(|(id, _)| *id).eq([Root, Sibling]));
    assert!(std::ptr::eq(updates[0].1.as_ref(), kept_identity));
    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Pruned(Child),
            Pruned(Child),
            Notified(Root, Child),
            BeforeClose(Child),
            Dropped(Child),
        ],
    );
}

#[test]
fn missing_popup_still_prunes_its_pending_updates() {
    for with_descendant in [false, true] {
        let trace = Trace::default();
        let mut popups = vec![popup(Root, Owner, &trace)];
        if with_descendant {
            popups.push(popup(Child, Missing, &trace));
        }
        let mut updates = vec![
            pending(Missing, &trace),
            pending(Root, &trace),
            pending(Missing, &trace),
            pending(Child, &trace),
        ];
        remove_subtree(&mut popups, &mut updates, Missing);
        assert!(popups.iter().map(|popup| popup.id).eq([Root]));
        if with_descendant {
            assert!(updates.iter().map(|(id, _)| *id).eq([Root]));
            assert_eq!(
                trace.borrow().as_slice(),
                &[
                    Pruned(Child),
                    BeforeClose(Child),
                    Dropped(Child),
                    Pruned(Missing),
                    Pruned(Missing),
                ],
            );
        } else {
            assert!(updates.iter().map(|(id, _)| *id).eq([Root, Child]));
            assert_eq!(
                trace.borrow().as_slice(),
                &[Pruned(Missing), Pruned(Missing)]
            );
        }
    }
}

#[test]
fn owner_close_removes_all_direct_subtrees_in_vector_order() {
    let trace = Trace::default();
    let mut popups = vec![
        popup(Owner, OtherOwner, &trace),
        popup(SecondRoot, Owner, &trace),
        popup(Root, Owner, &trace),
        popup(Child, Root, &trace),
        popup(SecondChild, SecondRoot, &trace),
        popup(Unrelated, OtherOwner, &trace),
    ];
    let mut updates = vec![pending(Owner, &trace), pending(Unrelated, &trace)];
    let expected = [
        Notified(SecondRoot, SecondChild),
        BeforeClose(SecondChild),
        Dropped(SecondChild),
        Notified(Owner, SecondRoot),
        BeforeClose(SecondRoot),
        Dropped(SecondRoot),
        Notified(Root, Child),
        BeforeClose(Child),
        Dropped(Child),
        Notified(Owner, Root),
        BeforeClose(Root),
        Dropped(Root),
    ];
    close_if_owner(&mut popups, &mut updates, Owner);
    assert!(popups.iter().map(|popup| popup.id).eq([Owner, Unrelated]));
    assert!(updates.iter().map(|(id, _)| *id).eq([Owner, Unrelated]));
    assert_eq!(trace.borrow().as_slice(), &expected);
    close_if_owner(&mut popups, &mut updates, Owner);
    assert!(popups.iter().map(|popup| popup.id).eq([Owner, Unrelated]));
    assert!(updates.iter().map(|(id, _)| *id).eq([Owner, Unrelated]));
    assert_eq!(trace.borrow().as_slice(), &expected);
}

#[test]
fn unknown_owner_close_is_a_noop() {
    let trace = Trace::default();
    let mut popups = vec![popup(Root, Owner, &trace)];
    let mut updates = vec![pending(Missing, &trace), pending(Root, &trace)];
    close_if_owner(&mut popups, &mut updates, Missing);
    assert!(popups.iter().map(|popup| popup.id).eq([Root]));
    assert!(updates.iter().map(|(id, _)| *id).eq([Missing, Root]));
    assert!(trace.borrow().is_empty());
}

fn assert_close_unwind(hook: Hook) {
    let trace = Trace::default();
    let mut root = popup(Root, Owner, &trace);
    let mut child = popup(Child, Root, &trace);
    match hook {
        Hook::ChildClosed => root.fault = Some(hook),
        Hook::BeforeClose => child.fault = Some(hook),
    }
    let mut popups = vec![root, child, popup(Sibling, Root, &trace)];
    let mut updates = vec![
        pending(Root, &trace),
        pending(Child, &trace),
        pending(Sibling, &trace),
    ];
    // Inspect the real collection after a deliberately interrupted recursive
    // close. Assert the typed payload so an unrelated assertion panic cannot
    // accidentally satisfy this test. The process-global panic hook is untouched.
    let caught = catch_unwind(AssertUnwindSafe(|| {
        remove_subtree(&mut popups, &mut updates, Root);
    }));
    let Err(payload) = caught else {
        panic!("the injected callback fault must unwind");
    };
    assert_eq!(payload.downcast_ref::<Hook>(), Some(&hook));
    assert!(popups.iter().map(|popup| popup.id).eq([Root, Sibling]));
    assert!(updates.iter().map(|(id, _)| *id).eq([Root, Sibling]));
    match hook {
        Hook::ChildClosed => assert_eq!(
            trace.borrow().as_slice(),
            &[Pruned(Child), Notified(Root, Child), Dropped(Child)],
        ),
        Hook::BeforeClose => assert_eq!(
            trace.borrow().as_slice(),
            &[
                Pruned(Child),
                Notified(Root, Child),
                BeforeClose(Child),
                Dropped(Child),
            ],
        ),
    }
}

#[test]
fn child_notification_unwind_drops_removed_child_without_closing_remaining_tree() {
    assert_close_unwind(Hook::ChildClosed);
}

#[test]
fn before_close_unwind_drops_removed_child_without_closing_remaining_tree() {
    assert_close_unwind(Hook::BeforeClose);
}
