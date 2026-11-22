//! Descendant-first removal with distinct normal-close and bulk-release effects.
//!
//! The caller retains the UI-thread collection; this module neither creates native
//! windows nor chooses suspension/shutdown timing. Bulk release bypasses normal
//! content notification/hide hooks, while sharing their descendant traversal.
//! IDs must remain stable and unique, ownership must be acyclic, and callbacks must
//! preserve those links without reentering collection mutation. Owners may be outside
//! the collection. Native parent retention and resource teardown remain the caller's
//! separate concerns; Rust release order alone does not certify native destruction.
//! Cancellation is injected and runs synchronously before entry removal; the
//! traversal does not borrow or select the caller's deferred-focus storage.

#[cfg(test)]
mod tests;

/// Only the operations required while closing an owned popup entry.
///
/// Static dispatch keeps traversal independent of native resources without adding
/// a context service or an opening/input/rendering interface to every popup.
pub(crate) trait ClosingPopup {
    type Id: Copy + Eq;

    fn id(&self) -> Self::Id;

    fn owner_id(&self) -> Self::Id;

    /// Notify a surviving parent while the removed child is still owned and alive.
    fn child_closed(&mut self, child: &Self);

    /// Run the existing close effect before releasing this entry's resources.
    fn before_close(&self);
}

fn remove_by_id<P: ClosingPopup>(
    popups: &mut Vec<P>,
    cancel_pending_focus: &mut impl FnMut(P::Id),
    window_id: P::Id,
) {
    // Prune stale queued updates even when the requested entry is already absent.
    // Keep the removed popup owned through both callbacks so parent notification
    // and native hiding happen before its fields and resources are destroyed.
    cancel_pending_focus(window_id);

    if let Some(index) = popups.iter().position(|popup| popup.id() == window_id) {
        let popup = popups.remove(index);

        if let Some(parent) = popups
            .iter_mut()
            .find(|parent| parent.id() == popup.owner_id())
        {
            parent.child_closed(&popup);
        }

        popup.before_close();
    }
}

/// Close descendants before their root, even when the root itself is absent.
pub(crate) fn remove_subtree<P: ClosingPopup>(
    popups: &mut Vec<P>,
    cancel_pending_focus: &mut impl FnMut(P::Id),
    window_id: P::Id,
) {
    visit_subtree(popups, window_id, &mut |popups, id| {
        remove_by_id(popups, cancel_pending_focus, id);
    });
}

fn visit_subtree<P: ClosingPopup>(
    popups: &mut Vec<P>,
    window_id: P::Id,
    remove: &mut impl FnMut(&mut Vec<P>, P::Id),
) {
    // Re-sample the live vector after every removal. Pre-collecting descendants
    // would allocate and change the callback/lookup order.
    while let Some(child_id) = popups
        .iter()
        .find(|popup| popup.owner_id() == window_id)
        .map(ClosingPopup::id)
    {
        visit_subtree(popups, child_id, remove);
    }

    remove(popups, window_id);
}

/// Release every entry child-first without content callbacks or native focus work.
/// Reusing the live traversal avoids assuming vector order is ownership order.
/// Work is quadratic in the small popup collection and only occurs on teardown;
/// it allocates no traversal snapshot and retains the vector's capacity.
pub(crate) fn release_all<P: ClosingPopup>(popups: &mut Vec<P>) {
    while let Some(id) = popups.first().map(ClosingPopup::id) {
        visit_subtree(popups, id, &mut |popups, id| {
            if let Some(index) = popups.iter().position(|popup| popup.id() == id) {
                drop(popups.remove(index));
            }
        });
    }
}

/// Close every direct subtree in vector order, retaining the owner and its updates.
pub(crate) fn close_if_owner<P: ClosingPopup>(
    popups: &mut Vec<P>,
    cancel_pending_focus: &mut impl FnMut(P::Id),
    owner_window_id: P::Id,
) {
    while let Some(window_id) = popups
        .iter()
        .find(|popup| popup.owner_id() == owner_window_id)
        .map(ClosingPopup::id)
    {
        remove_subtree(popups, cancel_pending_focus, window_id);
    }
}

/// Close the requested subtree, then each still-present popup ancestor.
///
/// Capture only the current owner before removal, and check its continued presence
/// afterward. Starting at the root would change sibling notification/cancellation/
/// release order; collecting ancestry would also skip these live boundaries. An
/// owner outside the popup collection must retain its own pending updates.
pub(crate) fn remove_hierarchy<P: ClosingPopup>(
    popups: &mut Vec<P>,
    cancel_pending_focus: &mut impl FnMut(P::Id),
    popup_window_id: P::Id,
) {
    let mut current_popup_id = Some(popup_window_id);

    while let Some(window_id) = current_popup_id {
        let owner_window_id = popups
            .iter()
            .find(|popup| popup.id() == window_id)
            .map(ClosingPopup::owner_id);
        remove_subtree(popups, cancel_pending_focus, window_id);
        current_popup_id =
            owner_window_id.filter(|owner| popups.iter().any(|popup| popup.id() == *owner));
    }
}
