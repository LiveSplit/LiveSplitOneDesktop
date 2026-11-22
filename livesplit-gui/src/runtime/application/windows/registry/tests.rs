//! Windowless identity publication, reuse and removed-resource lifetime coverage.
//!
//! Symbolic IDs and local Drop flags exercise the real registry without a native
//! window or GPU. Iteration order is deliberately unspecified; only descendant
//! cleanup before unlinking and resource retention across removal are contracts.

use crate::runtime::application::windows::registry::*;
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Key {
    Owner,
    Sibling,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Id {
    Owner,
    Replacement,
    Sibling,
}

struct Entry<'a> {
    id: Id,
    label: &'static str,
    dropped: &'a Cell<bool>,
}

impl RegisteredWindow for Entry<'_> {
    type NativeId = Id;

    fn native_id(&self) -> Id {
        self.id
    }
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.dropped.set(true);
    }
}

fn entry(id: Id, dropped: &Cell<bool>) -> Entry<'_> {
    Entry {
        id,
        label: "fixture.initial",
        dropped,
    }
}

#[test]
fn registration_exposes_paired_identity_and_borrowed_presentation_state() {
    let owner_drop = Cell::new(false);
    let sibling_drop = Cell::new(false);
    let mut registry = WindowRegistry::default();

    assert!(
        registry
            .insert(Key::Owner, entry(Id::Owner, &owner_drop))
            .is_ok()
    );

    assert!(
        registry
            .insert(Key::Sibling, entry(Id::Sibling, &sibling_drop))
            .is_ok()
    );

    assert_eq!(registry.key_for_native(Id::Owner), Some(Key::Owner));
    assert!(registry.contains_native(Id::Sibling));
    assert!(registry.is_current(Key::Owner, Id::Owner));
    assert!(!registry.is_current(Key::Owner, Id::Sibling));
    assert!(!registry.contains_native(Id::Replacement));
    registry
        .get_mut(&Key::Owner)
        .expect("the owner was registered")
        .label = "fixture.updated";

    for (key, state) in registry.iter_mut() {
        if *key == Key::Sibling {
            state.label = "fixture.sibling";
        }
    }

    assert_eq!(
        registry.get(&Key::Owner).map(|state| state.label),
        Some("fixture.updated")
    );

    assert_eq!(registry.keys().count(), 2);
    assert_eq!(registry.iter().count(), 2);

    assert!(
        registry
            .values()
            .any(|state| state.label == "fixture.sibling")
    );

    assert!(!owner_drop.get());
    assert!(!sibling_drop.get());
}

#[test]
fn duplicate_logical_or_native_identity_returns_incoming_state_without_replacement() {
    let owner_drop = Cell::new(false);
    let rejected_drop = Cell::new(false);
    let mut registry = WindowRegistry::default();

    assert!(
        registry
            .insert(Key::Owner, entry(Id::Owner, &owner_drop))
            .is_ok()
    );

    for (key, id) in [(Key::Owner, Id::Replacement), (Key::Sibling, Id::Owner)] {
        rejected_drop.set(false);
        let rejected = registry
            .insert(key, entry(id, &rejected_drop))
            .expect_err("either duplicate identity must reject the incoming entry");
        assert_eq!(rejected.id, id);
        assert!(!rejected_drop.get());
        assert!(!owner_drop.get());
        assert!(registry.is_current(Key::Owner, Id::Owner));
        assert_eq!(registry.key_for_native(Id::Owner), Some(Key::Owner));
        assert!(registry.get(&Key::Sibling).is_none());
        assert!(!registry.contains_native(Id::Replacement));
        drop(rejected);
        assert!(rejected_drop.get());
    }
}

#[test]
fn removal_unlinks_old_native_identity_before_reusing_the_logical_key() {
    let owner_drop = Cell::new(false);
    let replacement_drop = Cell::new(false);
    let closed_descendants = Cell::new(false);
    let mut registry = WindowRegistry::default();

    assert!(
        registry
            .insert(Key::Owner, entry(Id::Owner, &owner_drop))
            .is_ok()
    );

    let removed = registry
        .remove(&Key::Owner, |state| {
            assert_eq!(state.id, Id::Owner);
            assert!(!owner_drop.get());
            closed_descendants.set(true);
        })
        .expect("the owner was registered");
    assert!(closed_descendants.get());
    assert!(!owner_drop.get());
    assert_eq!(registry.key_for_native(Id::Owner), None);
    assert!(!registry.is_current(Key::Owner, Id::Owner));

    assert!(
        registry
            .insert(Key::Owner, entry(Id::Replacement, &replacement_drop))
            .is_ok()
    );

    assert!(!registry.is_current(Key::Owner, Id::Owner));
    assert!(registry.is_current(Key::Owner, Id::Replacement));
    assert_eq!(registry.key_for_native(Id::Replacement), Some(Key::Owner));
    drop(removed);
    assert!(owner_drop.get());
    assert!(!replacement_drop.get());

    assert!(
        registry
            .remove(&Key::Sibling, |_| panic!(
                "a missing owner has no descendants"
            ))
            .is_none()
    );

    assert!(registry.is_current(Key::Owner, Id::Replacement));
}

#[test]
fn descendant_cleanup_unwind_keeps_both_indices_published() {
    let owner_drop = Cell::new(false);
    let mut registry = WindowRegistry::default();

    assert!(
        registry
            .insert(Key::Owner, entry(Id::Owner, &owner_drop))
            .is_ok()
    );

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        registry.remove(&Key::Owner, |_| {
            panic!("injected descendant cleanup failure")
        });
    }));
    assert!(outcome.is_err());
    assert!(!owner_drop.get());
    assert!(registry.get(&Key::Owner).is_some());
    assert!(registry.is_current(Key::Owner, Id::Owner));
    assert_eq!(registry.key_for_native(Id::Owner), Some(Key::Owner));
}

#[test]
fn bulk_release_closes_descendants_first_and_retains_both_map_allocations() {
    let owner_drop = Cell::new(false);
    let sibling_drop = Cell::new(false);
    let mut registry = WindowRegistry::default();

    assert!(
        registry
            .insert(Key::Owner, entry(Id::Owner, &owner_drop))
            .is_ok()
    );

    assert!(
        registry
            .insert(Key::Sibling, entry(Id::Sibling, &sibling_drop))
            .is_ok()
    );

    let capacities = (registry.windows.capacity(), registry.native_ids.capacity());
    registry.clear(|| {
        assert!(!owner_drop.get());
        assert!(!sibling_drop.get());
    });
    assert!(owner_drop.get());
    assert!(sibling_drop.get());
    assert!(registry.is_empty());
    assert!(!registry.contains_native(Id::Owner));
    assert!(!registry.contains_native(Id::Sibling));

    assert_eq!(
        (registry.windows.capacity(), registry.native_ids.capacity()),
        capacities
    );

    registry.clear(|| {});
    assert!(registry.is_empty());

    assert_eq!(
        (registry.windows.capacity(), registry.native_ids.capacity()),
        capacities
    );
}
