//! Which window logically owns each dialog.
//!
//! Ownership decides which dialogs close together with a window: closing a
//! window closes every dialog it owns. Only dialogs are recorded here. The
//! main window's auxiliary windows (the editors, settings and About) are not;
//! the window lifecycle closes them explicitly when the main window closes.
//! Which owner a dialog gets is decided when it opens: one requested for an
//! owner that has already closed is owned by the main window instead.
//!
//! This module only records the relation. Opening and closing windows, and
//! the order their cleanup runs in, belong to the window lifecycle.

use livesplit_gui::WindowKey;
use std::collections::HashMap;

/// Each owned window's owner, and each owner's children in the order they
/// opened. Both maps describe one relation and only this type changes them.
#[derive(Default)]
pub struct Tree {
    owners: HashMap<WindowKey, WindowKey>,
    children: HashMap<WindowKey, Vec<WindowKey>>,
}

impl Tree {
    /// Record `child` as owned by `owner`, after the windows it already owns.
    /// `child` must be a fresh key that has no owner yet: dialog keys are
    /// never reused, and recording a second owner would leave the child in
    /// the first owner's list as well.
    pub fn insert(&mut self, child: WindowKey, owner: WindowKey) {
        let previous = self.owners.insert(child, owner);
        debug_assert!(previous.is_none(), "{child:?} already has an owner");
        self.children.entry(owner).or_default().push(child);
    }

    // Only tests ask: closing a window learns its owner from `remove`.
    #[cfg(test)]
    pub fn owner(&self, child: WindowKey) -> Option<WindowKey> {
        self.owners.get(&child).copied()
    }

    /// The windows `owner` owns, oldest first.
    pub fn children(&self, owner: WindowKey) -> &[WindowKey] {
        self.children.get(&owner).map_or(&[], Vec::as_slice)
    }

    /// Detach `owner`'s children from it and return them, oldest first. Each
    /// child still reports `owner` until it is removed itself, so closing the
    /// children one by one can still tell what owned them.
    pub fn take_children(&mut self, owner: WindowKey) -> Vec<WindowKey> {
        self.children.remove(&owner).unwrap_or_default()
    }

    /// Forget `child`'s owner and drop it from that owner's children.
    /// Returns the owner it had.
    pub fn remove(&mut self, child: WindowKey) -> Option<WindowKey> {
        let owner = self.owners.remove(&child)?;
        let now_childless = self.children.get_mut(&owner).is_some_and(|children| {
            children.retain(|key| *key != child);
            children.is_empty()
        });

        if now_childless {
            self.children.remove(&owner);
        }

        Some(owner)
    }

    // Only tests ask: the application looks windows up by key.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.owners.is_empty() && self.children.is_empty()
    }
}

#[cfg(test)]
mod tests {
    //! The ownership relation on its own, without windows or an application.

    use super::Tree;
    use livesplit_gui::WindowKey;

    const OWNER: WindowKey = WindowKey::new(1);
    const FIRST: WindowKey = WindowKey::new(2);
    const SECOND: WindowKey = WindowKey::new(3);

    #[test]
    fn children_are_listed_oldest_first_and_report_their_owner() {
        let mut tree = Tree::default();
        tree.insert(FIRST, OWNER);
        tree.insert(SECOND, OWNER);

        assert_eq!(tree.children(OWNER), [FIRST, SECOND]);
        assert_eq!(tree.owner(SECOND), Some(OWNER));
        assert_eq!(tree.children(FIRST), []);
    }

    #[test]
    fn removing_the_last_child_leaves_the_tree_empty() {
        let mut tree = Tree::default();
        tree.insert(FIRST, OWNER);
        tree.insert(SECOND, OWNER);

        assert_eq!(tree.remove(FIRST), Some(OWNER));
        assert_eq!(tree.children(OWNER), [SECOND]);
        assert_eq!(tree.remove(SECOND), Some(OWNER));
        assert!(tree.is_empty());
        assert_eq!(tree.remove(SECOND), None);
    }

    #[test]
    fn taken_children_keep_their_owner_until_removed() {
        let mut tree = Tree::default();
        tree.insert(FIRST, OWNER);

        assert_eq!(tree.take_children(OWNER), [FIRST]);
        assert_eq!(tree.children(OWNER), []);
        assert_eq!(tree.owner(FIRST), Some(OWNER));
        assert_eq!(tree.remove(FIRST), Some(OWNER));
        assert!(tree.is_empty());
    }
}
