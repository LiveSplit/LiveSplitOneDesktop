//! Windowless ownership and failure coverage for immutable parent guards.
//!
//! Tokens record release rather than emulating native windows or presenters. These
//! tests establish strong ownership through nested guards; backend destruction and
//! resource/guard field ordering additionally require native integration coverage.

use crate::runtime::application::windows::lifetime::*;
use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Id {
    Owner,
    Root,
    Child,
}

struct Token<'a>(Id, &'a RefCell<Vec<Id>>);

impl Drop for Token<'_> {
    fn drop(&mut self) {
        self.1.borrow_mut().push(self.0);
    }
}

#[test]
fn descendant_keeps_entire_ancestry_alive_until_child_release() {
    let released = RefCell::default();
    let owner = Rc::new(Token(Id::Owner, &released));
    let weak_owner = Rc::downgrade(&owner);
    let owner = WindowLifetime::new(owner, None);
    let root = Rc::new(Token(Id::Root, &released));
    let weak_root = Rc::downgrade(&root);
    let root = WindowLifetime::new(root, Some(owner.clone()));
    let child = WindowLifetime::new(Rc::new(Token(Id::Child, &released)), Some(root.clone()));
    drop(owner);
    drop(root);
    assert!(weak_owner.upgrade().is_some());
    assert!(weak_root.upgrade().is_some());
    assert_eq!(child.window().0, Id::Child);
    assert!(released.borrow().is_empty());
    drop(child);
    assert!(weak_owner.upgrade().is_none());
    assert!(weak_root.upgrade().is_none());
    assert_eq!(*released.borrow(), [Id::Child, Id::Root, Id::Owner]);
}

#[test]
fn construction_unwind_releases_child_before_its_only_parent_guard() {
    let released = RefCell::default();
    let parent = WindowLifetime::new(Rc::new(Token(Id::Owner, &released)), None);
    let child = WindowLifetime::new(Rc::new(Token(Id::Child, &released)), Some(parent));
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let _during_construction = child;
        panic!("injected construction failure");
    }));
    assert!(outcome.is_err());
    assert_eq!(*released.borrow(), [Id::Child, Id::Owner]);
}
