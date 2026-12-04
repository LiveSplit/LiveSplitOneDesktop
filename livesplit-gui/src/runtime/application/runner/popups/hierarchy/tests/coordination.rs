//! Focus and close flows through the owner of live entries and deferred decisions.
//!
//! Inert entries supply focus/pointer observations and record their release. These
//! tests assert surviving branches and required child/parent lifetime, without
//! constructing windows or fixing private lookup counts and unrelated sibling order.

use crate::{
    popup::PopupClose,
    runtime::application::runner::popups::{
        hierarchy::{
            PopupHierarchy,
            tests::{Child, Grandchild, Id, OtherOwner, Owner, Root},
        },
        lifecycle::ClosingPopup,
    },
};
use std::cell::RefCell;

struct Entry<'a> {
    id: Id,
    owner: Id,
    focused: bool,
    focusable: bool,
    pointer: bool,
    released: &'a RefCell<Vec<Id>>,
}

impl ClosingPopup for Entry<'_> {
    type Id = Id;

    fn id(&self) -> Id {
        self.id
    }

    fn owner_id(&self) -> Id {
        self.owner
    }

    fn child_closed(&mut self, _child: &Self) {}

    fn before_close(&self) {}
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.released.borrow_mut().push(self.id);
    }
}

fn entry(id: Id, owner: Id, released: &RefCell<Vec<Id>>) -> Entry<'_> {
    Entry {
        id,
        owner,
        focused: false,
        focusable: true,
        pointer: false,
        released,
    }
}

#[test]
fn selection_activity_follows_focus_through_menus_but_not_into_another_window() {
    let released = RefCell::default();
    let mut hierarchy: PopupHierarchy<_, PopupClose> = PopupHierarchy::new();
    hierarchy.insert(entry(Root, Owner, &released));
    hierarchy.insert(entry(Child, Root, &released));
    hierarchy.insert(entry(Grandchild, Child, &released));
    let ordinary = |id| matches!(id, Owner | OtherOwner);

    for focused in [Owner, Root, Child, Grandchild] {
        assert!(hierarchy.selection_active(Owner, Some(focused), ordinary));
        assert!(!hierarchy.selection_active(OtherOwner, Some(focused), ordinary));
    }

    assert!(!hierarchy.selection_active(Owner, None, ordinary));
    assert!(!hierarchy.selection_active(Owner, Some(OtherOwner), ordinary));
    hierarchy.close(Root, PopupClose::Subtree);
    assert!(!hierarchy.selection_active(Owner, Some(Child), ordinary));
}

fn settle(hierarchy: &mut PopupHierarchy<Entry<'_>, PopupClose>, owner_focused: bool) {
    hierarchy.take_pending_focus().resolve(
        hierarchy,
        |hierarchy, id| {
            hierarchy.has_interaction(
                id,
                |owner| matches!(owner, Owner | OtherOwner),
                |_| owner_focused,
                |entry| entry.focused,
                |entry| entry.pointer,
            )
        },
        |hierarchy, id, scope| hierarchy.close(id, scope),
    );
}

#[test]
fn an_owner_reaches_only_the_popup_it_opened_and_its_replacement() {
    let released = RefCell::default();
    let mut hierarchy: PopupHierarchy<_, PopupClose> = PopupHierarchy::new();
    hierarchy.insert(entry(Root, Owner, &released));
    hierarchy.insert(entry(Child, Root, &released));

    // Owner events go to the direct child only; the child's own popup is
    // reached through the child.
    assert_eq!(hierarchy.owned_by(Owner).map(|entry| entry.id), Some(Root));
    assert_eq!(hierarchy.owned_by(Root).map(|entry| entry.id), Some(Child));
    assert!(hierarchy.owned_by(Child).is_none());
    assert!(hierarchy.owned_by(OtherOwner).is_none());

    // Admitting a replacement closes the previous branch first, so the owner
    // still has exactly one popup afterwards.
    assert!(hierarchy.prepare_open(Owner, true, |entry| entry.focusable));
    hierarchy.insert(entry(Grandchild, Owner, &released));
    assert_eq!(
        hierarchy.owned_by(Owner).map(|entry| entry.id),
        Some(Grandchild)
    );
    assert_eq!(hierarchy.len(), 1);
}

#[test]
fn a_rearmed_tooltip_cannot_replace_a_menu_or_its_submenu() {
    let released = RefCell::default();
    let mut hierarchy: PopupHierarchy<_, PopupClose> = PopupHierarchy::new();
    hierarchy.insert(entry(Child, Owner, &released)).focusable = false;

    // Activation replaces the original tooltip before native menu focus has
    // arrived. A subsequent hover refresh must not undo that activation.
    assert!(hierarchy.prepare_open(Owner, true, |entry| entry.focusable));
    assert_eq!(*released.borrow(), [Child]);
    hierarchy.insert(entry(Root, Owner, &released));
    hierarchy.defer_focus(Root, PopupClose::Hierarchy);
    assert!(!hierarchy.prepare_open(Owner, false, |entry| entry.focusable));
    assert_eq!(hierarchy.len(), 1);
    assert!(!hierarchy.pending_focus_is_empty());
    assert_eq!(*released.borrow(), [Child]);

    hierarchy.insert(entry(Grandchild, Root, &released));
    assert!(!hierarchy.prepare_open(Root, false, |entry| entry.focusable));
    assert!(!hierarchy.prepare_open(Owner, false, |entry| entry.focusable));

    assert!(
        hierarchy
            .iter()
            .map(|entry| entry.id)
            .eq([Root, Grandchild])
    );

    assert_eq!(*released.borrow(), [Child]);

    // Another interactive action still replaces the entire owned branch and
    // cancels its staged blur, just as it did before passive admission existed.
    assert!(hierarchy.prepare_open(Owner, true, |entry| entry.focusable));
    assert!(hierarchy.is_empty());
    assert!(hierarchy.pending_focus_is_empty());
    assert_eq!(*released.borrow(), [Child, Grandchild, Root]);
}

#[test]
fn passive_replacement_remains_local_and_menu_child_help_still_opens() {
    let released = RefCell::default();
    let mut hierarchy: PopupHierarchy<_, PopupClose> = PopupHierarchy::new();
    hierarchy.insert(entry(Root, Owner, &released));

    // A menu can explain its rows and icon actions without replacing itself.
    assert!(hierarchy.prepare_open(Root, false, |entry| entry.focusable));
    hierarchy.insert(entry(Child, Root, &released)).focusable = false;
    assert!(hierarchy.prepare_open(Root, false, |entry| entry.focusable));
    assert_eq!(*released.borrow(), [Child]);
    assert!(hierarchy.iter().map(|entry| entry.id).eq([Root]));

    // An unrelated window's tooltip neither dismisses nor gets blocked by Root.
    assert!(hierarchy.prepare_open(OtherOwner, false, |entry| entry.focusable));
    hierarchy
        .insert(entry(Grandchild, OtherOwner, &released))
        .focusable = false;
    assert!(!hierarchy.prepare_open(Owner, false, |entry| entry.focusable));

    assert!(
        hierarchy
            .iter()
            .map(|entry| entry.id)
            .eq([Root, Grandchild])
    );

    assert_eq!(*released.borrow(), [Child]);
}

#[test]
fn refocus_and_internal_handoff_keep_popups_until_external_blur() {
    let released = RefCell::default();
    let mut hierarchy = PopupHierarchy::new();
    hierarchy.insert(entry(Root, Owner, &released)).pointer = true;
    hierarchy.insert(entry(Child, Root, &released)).focused = true;
    assert_eq!(hierarchy.input_target(Owner, |_| true), Some(Child));

    // A focused submenu keeps the chain alive even while its ordinary owner is
    // blurred. Refocus cancels a queued close before the next settling boundary.
    hierarchy.defer_focus(Root, PopupClose::Hierarchy);
    settle(&mut hierarchy, false);
    assert_eq!(hierarchy.len(), 2);
    hierarchy.iter_mut().for_each(|entry| entry.focused = false);
    hierarchy.defer_focus(Root, PopupClose::Hierarchy);
    hierarchy.refocused(Root);
    settle(&mut hierarchy, false);
    assert_eq!(hierarchy.len(), 2);

    // Pointer presence only keeps the hierarchy open while the app owns focus;
    // otherwise an application switch would leave a menu stranded on X11.
    hierarchy.defer_focus(Root, PopupClose::Hierarchy);
    settle(&mut hierarchy, true);
    assert_eq!(hierarchy.len(), 2);
    assert!(released.borrow().is_empty());
    hierarchy.defer_focus(Root, PopupClose::Hierarchy);
    settle(&mut hierarchy, false);
    assert!(hierarchy.is_empty());
    assert!(hierarchy.pending_focus_is_empty());
    assert_eq!(*released.borrow(), [Child, Root]);
}

#[test]
fn source_close_cancels_branch_decisions_without_closing_other_roots() {
    let released = RefCell::default();
    let mut hierarchy = PopupHierarchy::new();
    hierarchy.insert(entry(Root, Owner, &released));
    hierarchy.insert(entry(Child, Root, &released));
    hierarchy.insert(entry(Grandchild, OtherOwner, &released));
    hierarchy.defer_focus(Child, PopupClose::Hierarchy);
    hierarchy.defer_focus(Grandchild, PopupClose::Subtree);
    hierarchy.close_matching(|entry| entry.id == Child);

    assert!(
        hierarchy
            .iter()
            .map(|entry| entry.id)
            .eq([Root, Grandchild])
    );

    assert_eq!(*released.borrow(), [Child]);

    // The removed child's stale hierarchy close must not ascend into Root. The
    // other owner's decision still resolves, proving cancellation is scoped.
    settle(&mut hierarchy, false);
    assert!(hierarchy.iter().map(|entry| entry.id).eq([Root]));
    assert!(hierarchy.pending_focus_is_empty());
    hierarchy.close_owned(Owner);
    assert!(hierarchy.is_empty());
    assert_eq!(released.borrow().len(), 3);
}

#[test]
fn palette_dismissal_closes_all_roots_child_first_and_cancels_blur_work() {
    let released = RefCell::default();
    let mut hierarchy = PopupHierarchy::new();
    hierarchy.insert(entry(Root, Owner, &released));
    hierarchy.insert(entry(Child, Root, &released));
    hierarchy.insert(entry(Grandchild, OtherOwner, &released));
    hierarchy.defer_focus(Child, PopupClose::Hierarchy);
    hierarchy.defer_focus(Grandchild, PopupClose::Subtree);
    hierarchy.dismiss_all();
    assert!(hierarchy.is_empty());
    assert!(hierarchy.pending_focus_is_empty());
    assert_eq!(*released.borrow(), [Child, Root, Grandchild]);
    settle(&mut hierarchy, false);
    assert_eq!(released.borrow().len(), 3);
}

#[test]
fn explicit_and_implicit_teardown_discard_pending_work_before_releasing_children() {
    use std::cell::Cell;
    struct Pending<'a>(&'a Cell<bool>, &'a RefCell<Vec<Id>>);
    impl Drop for Pending<'_> {
        fn drop(&mut self) {
            assert!(
                self.1.borrow().is_empty(),
                "stale blur payload must release before entries"
            );

            self.0.set(true);
        }
    }

    for implicit in [false, true] {
        let released = RefCell::default();
        let pending_released = Cell::new(false);
        let mut hierarchy = PopupHierarchy::new();
        hierarchy.insert(entry(Root, Owner, &released));
        hierarchy.insert(entry(Child, Root, &released));
        hierarchy.defer_focus(Root, Pending(&pending_released, &released));

        if implicit {
            drop(hierarchy);
        } else {
            hierarchy.teardown();
            assert!(hierarchy.is_empty());
            assert!(hierarchy.pending_focus_is_empty());
            hierarchy.teardown();
        }

        assert!(pending_released.get());
        assert_eq!(*released.borrow(), [Child, Root]);
    }
}
