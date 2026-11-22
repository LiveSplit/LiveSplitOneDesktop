//! Windowless ancestry and query-order coverage through the production lookup.
//!
//! Entries provide inert owner/registration observations, without native handles
//! or a second traversal implementation. Each trace borrow ends in its callback;
//! changed observations are supplied between independent queries, never mid-walk.

use crate::runtime::application::runner::popups::hierarchy::*;
use Effect::{OwnerOf, Registered};
use Id::{Child, Grandchild, Missing, OtherOwner, Owner, Root};
use std::cell::RefCell;

mod coordination;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Id {
    Owner,
    OtherOwner,
    Root,
    Child,
    Grandchild,
    Missing,
}

#[derive(Debug, Eq, PartialEq)]
enum Effect {
    OwnerOf(Id),
    Registered(Id),
}

type Trace = RefCell<Vec<Effect>>;

fn observe(
    trace: &Trace,
    start: Id,
    entries: &[(Id, Id)],
    ordinary_windows: &[Id],
) -> Option<HierarchyRoot<Id>> {
    find_root(
        start,
        |id| {
            trace.borrow_mut().push(OwnerOf(id));
            entries
                .iter()
                .find(|entry| entry.0 == id)
                .map(|entry| entry.1)
        },
        |id| {
            trace.borrow_mut().push(Registered(id));
            ordinary_windows.contains(&id)
        },
    )
}

#[test]
fn direct_root_stops_before_querying_the_ordinary_owner_as_a_popup() {
    let trace = Trace::default();

    assert_eq!(
        observe(&trace, Root, &[(Root, Owner)], &[Owner]),
        Some(HierarchyRoot {
            popup_id: Root,
            owner_id: Owner,
        })
    );

    assert_eq!(*trace.borrow(), [OwnerOf(Root), Registered(Owner)]);
}

#[test]
fn nested_chain_returns_root_popup_and_owner_in_live_query_order() {
    let trace = Trace::default();
    // Storage order differs from ancestry, so traversal must use owner links.
    let entries = [(Root, Owner), (Grandchild, Child), (Child, Root)];

    assert_eq!(
        observe(&trace, Grandchild, &entries, &[Owner]),
        Some(HierarchyRoot {
            popup_id: Root,
            owner_id: Owner,
        })
    );

    assert_eq!(
        *trace.borrow(),
        [
            OwnerOf(Grandchild),
            Registered(Child),
            OwnerOf(Child),
            Registered(Root),
            OwnerOf(Root),
            Registered(Owner),
        ]
    );
}

#[test]
fn missing_start_or_ancestor_returns_no_partial_root_and_skips_extra_queries() {
    let trace = Trace::default();
    let entries = [(Child, Missing)];
    assert_eq!(observe(&trace, Missing, &entries, &[Owner]), None);
    assert_eq!(*trace.borrow(), [OwnerOf(Missing)]);
    trace.borrow_mut().clear();
    assert_eq!(observe(&trace, Child, &entries, &[Owner]), None);

    assert_eq!(
        *trace.borrow(),
        [OwnerOf(Child), Registered(Missing), OwnerOf(Missing)]
    );
}

#[test]
fn independent_queries_observe_changed_links_and_window_registration() {
    let trace = Trace::default();

    assert_eq!(
        observe(&trace, Root, &[(Root, Owner)], &[Owner]),
        Some(HierarchyRoot {
            popup_id: Root,
            owner_id: Owner,
        })
    );

    // A changed owner that is not registered is an orphan, even though the
    // previous query reached an ordinary window. Registration can change later.
    let changed = [(Root, OtherOwner)];
    assert_eq!(observe(&trace, Root, &changed, &[Owner]), None);

    assert_eq!(
        observe(&trace, Root, &changed, &[OtherOwner]),
        Some(HierarchyRoot {
            popup_id: Root,
            owner_id: OtherOwner,
        })
    );

    assert_eq!(
        *trace.borrow(),
        [
            OwnerOf(Root),
            Registered(Owner),
            OwnerOf(Root),
            Registered(OtherOwner),
            OwnerOf(OtherOwner),
            OwnerOf(Root),
            Registered(OtherOwner),
        ]
    );
}
