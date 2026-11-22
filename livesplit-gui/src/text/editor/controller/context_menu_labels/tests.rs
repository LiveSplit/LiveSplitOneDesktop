//! Snapshot lifetime and instance isolation for caller-owned menu text.
//!
//! These fixtures use opaque labels and no language selection, fonts or windows.
//! Held snapshots remain readable during replacement without a dynamic borrow.

use crate::text::editor::controller::context_menu_labels::*;

#[test]
fn held_snapshots_survive_replacement_while_clones_observe_current_labels() {
    let labels = test_context_menu_labels();
    let reader = labels.clone();
    let original = reader.snapshot();
    let mut replacement = (*original).clone();
    replacement.cut = "replacement.cut".into();
    labels.set(replacement.clone());

    assert_eq!(&*reader.snapshot(), &replacement);
    assert_eq!(original.cut, "fixture.cut");
    assert!(Rc::ptr_eq(&reader.snapshot(), &labels.snapshot()));
    assert!(!Rc::ptr_eq(&original, &labels.snapshot()));
}

#[test]
fn separate_label_contexts_do_not_share_selection() {
    let first = test_context_menu_labels();
    let second = test_context_menu_labels();
    let second_original = second.snapshot();
    let mut changed = (*first.snapshot()).clone();
    changed.paste = "replacement.paste".into();
    first.set(changed.clone());

    assert_eq!(&*first.snapshot(), &changed);
    assert_eq!(&*second.snapshot(), &*second_original);
    assert!(Rc::ptr_eq(&second_original, &second.snapshot()));
}
