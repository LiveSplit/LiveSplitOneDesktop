//! UI-thread popup ownership, close scope and deferred focus coordination.
//!
//! Callers supply stable, unique IDs and acyclic ownership links during each query.
//! Entries retain their content/native resources; callers create them and supply
//! native interaction observations. This module owns their collection and staged
//! blur decisions, not window creation, rendering, application hooks or scheduling.
//! Missing links return no root; callers must query again after effects rather
//! than retain this observation as an authoritative hierarchy cache.

use crate::{
    popup::PopupClose,
    runtime::application::runner::popups::{
        focus::{self, DeferredPopupFocus, PopupFocusSnapshot},
        input,
        lifecycle::{self, ClosingPopup},
    },
};
use std::slice::{Iter, IterMut};

#[cfg(test)]
mod tests;

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
mod native_observations;

/// The sole owner of live popup entries and their staged close decisions.
///
/// Native code may update an entry through a slice iterator, but cannot remove it
/// without the cancellation/close protocol. Entries precede pending updates to
/// retain their destruction order. Bulk release is deliberately separate from
/// normal close hooks; each native entry must retain its parents through teardown.
pub(crate) struct PopupHierarchy<P: ClosingPopup, U> {
    entries: Vec<P>,
    membership_changed: bool,
    // Focus can legitimately bounce around within a popup hierarchy while it stays
    // open, especially when moving between parent menus and submenus. We therefore
    // defer popup close requests that come from blur/focus-loss style signals and
    // only apply them after the hierarchy has had a chance to settle.
    pending_focus: DeferredPopupFocus<P::Id, U>,
}

impl<P: ClosingPopup, U> PopupHierarchy<P, U> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            membership_changed: false,
            pending_focus: DeferredPopupFocus::new(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn iter(&self) -> Iter<'_, P> {
        self.entries.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> IterMut<'_, P> {
        self.entries.iter_mut()
    }

    /// The open popup with `id`. The search is linear in the number of open
    /// popups, which is typically small: an owner has at most one popup,
    /// though popups nest and several windows may each have their own.
    pub(crate) fn get(&self, id: P::Id) -> Option<&P> {
        self.entries.iter().find(|entry| entry.id() == id)
    }

    /// The open popup with `id`, mutably.
    pub(crate) fn get_mut(&mut self, id: P::Id) -> Option<&mut P> {
        self.entries.iter_mut().find(|entry| entry.id() == id)
    }

    pub(crate) fn contains(&self, id: P::Id) -> bool {
        self.get(id).is_some()
    }

    /// The popup that `owner` opened, if it is still open.
    ///
    /// An owner has at most one popup at a time. Every popup enters through
    /// `prepare_open` and then `insert`, and `prepare_open` either refuses
    /// the newcomer or first closes everything the owner opened; `insert`
    /// checks this in debug builds. Callers that forward owner events rely on
    /// it to reach the child without collecting a list of ids on every event.
    pub(crate) fn owned_by(&mut self, owner: P::Id) -> Option<&mut P> {
        self.entries
            .iter_mut()
            .find(|entry| entry.owner_id() == owner)
    }

    /// Publish only a fully constructed entry. Return it for the native show step,
    /// avoiding a second lookup and keeping construction failures outside storage.
    pub(crate) fn insert(&mut self, entry: P) -> &mut P {
        debug_assert!(
            !self
                .entries
                .iter()
                .any(|existing| existing.owner_id() == entry.owner_id()),
            "prepare_open must close an owner's popup before another one is inserted",
        );

        let index = self.entries.len();
        self.entries.push(entry);
        self.membership_changed = true;
        &mut self.entries[index]
    }

    /// Consume membership changes together after a command batch. A repaint or
    /// a selection change within the same popup never changes the input host.
    pub(crate) fn take_membership_change(&mut self) -> bool {
        std::mem::take(&mut self.membership_changed)
    }

    pub(crate) fn close(&mut self, id: P::Id, scope: PopupClose) {
        let before = self.entries.len();
        let cancel = &mut |id| self.pending_focus.cancel(id);

        match scope {
            PopupClose::None => {}
            PopupClose::Subtree => lifecycle::remove_subtree(&mut self.entries, cancel, id),
            PopupClose::Hierarchy => lifecycle::remove_hierarchy(&mut self.entries, cancel, id),
        }

        self.membership_changed |= before != self.entries.len();
    }

    pub(crate) fn close_owned(&mut self, owner: P::Id) {
        let before = self.entries.len();
        lifecycle::close_if_owner(
            &mut self.entries,
            &mut |id| self.pending_focus.cancel(id),
            owner,
        );
        self.membership_changed |= before != self.entries.len();
    }

    /// Admit a replacement before closing any owned subtree. Passive help must
    /// never replace an interactive popup: layout/pointer refreshes can rearm a
    /// tooltip immediately after its control opens a menu. Focus eligibility,
    /// rather than the current native focus, keeps this rule valid during the
    /// asynchronous handoff into a newly created menu or dropdown.
    ///
    /// Interactive replacements retain normal descendant-first closure. A menu
    /// may still show its own child tooltip when it has no interactive child;
    /// popups belonging to other owners do not affect this decision.
    pub(crate) fn prepare_open(
        &mut self,
        owner: P::Id,
        incoming_wants_focus: bool,
        wants_focus: impl FnMut(&P) -> bool,
    ) -> bool {
        if !incoming_wants_focus && self.input_target(owner, wants_focus).is_some() {
            return false;
        }

        self.close_owned(owner);
        true
    }

    /// Dismiss transient content after a palette change, using ordinary close
    /// effects and cancelling pending focus decisions for every descendant.
    pub(crate) fn dismiss_all(&mut self) {
        while let Some(id) = self.entries.first().map(ClosingPopup::id) {
            self.close(id, PopupClose::Hierarchy);
        }
    }

    /// Source replacement closes only the first matching subtree, independently
    /// of native focus. The caller supplies content-specific source identity.
    pub(crate) fn close_matching(&mut self, mut matches: impl FnMut(&P) -> bool) {
        if let Some(id) = self
            .entries
            .iter()
            .find(|entry| matches(entry))
            .map(ClosingPopup::id)
        {
            self.close(id, PopupClose::Subtree);
        }
    }

    pub(crate) fn defer_focus(&mut self, id: P::Id, update: U) {
        self.pending_focus.defer(id, update);
    }

    pub(crate) fn refocused(&mut self, id: P::Id) {
        self.pending_focus.cancel(id);
    }

    pub(crate) fn take_pending_focus(&mut self) -> PopupFocusSnapshot<P::Id, U> {
        self.pending_focus.take_pending()
    }

    pub(crate) fn root(
        &self,
        id: P::Id,
        is_ordinary_window: impl FnMut(P::Id) -> bool,
    ) -> Option<HierarchyRoot<P::Id>> {
        find_root(
            id,
            |id| self.get(id).map(ClosingPopup::owner_id),
            is_ordinary_window,
        )
    }

    /// A retained selection stays active while focus moves into an owned menu.
    /// Popup existence or hover alone cannot make an inactive application active.
    pub(crate) fn selection_active(
        &self,
        owner: P::Id,
        focused: Option<P::Id>,
        is_ordinary_window: impl FnMut(P::Id) -> bool,
    ) -> bool {
        focused.is_some_and(|focused| {
            focused == owner
                || self
                    .root(focused, is_ordinary_window)
                    .is_some_and(|root| root.owner_id == owner)
        })
    }

    pub(crate) fn input_target(
        &self,
        owner: P::Id,
        wants_focus: impl FnMut(&P) -> bool,
    ) -> Option<P::Id> {
        input::topmost_focusable_descendant(
            &self.entries,
            owner,
            ClosingPopup::id,
            ClosingPopup::owner_id,
            wants_focus,
        )
    }

    /// Keep root and owner observations independent and native queries lazy.
    /// X11 distinguishes real application switches from internal transfers using
    /// native focus and pointer presence; caching or eager reads changes dismissal.
    pub(crate) fn has_interaction(
        &self,
        id: P::Id,
        is_ordinary_window: impl Fn(P::Id) -> bool,
        owner_focused: impl FnOnce(P::Id) -> bool,
        native_focused: impl FnMut(&P) -> bool,
        pointer_present: impl FnMut(&P) -> bool,
    ) -> bool {
        focus::has_interaction(
            self.root(id, &is_ordinary_window).map(|root| root.popup_id),
            || {
                self.root(id, &is_ordinary_window)
                    .is_some_and(|root| owner_focused(root.owner_id))
            },
            &self.entries,
            |entry| {
                self.root(entry.id(), &is_ordinary_window)
                    .map(|root| root.popup_id)
            },
            native_focused,
            pointer_present,
        )
    }

    /// Discard stale work and release descendants before ancestors, without close
    /// hooks, application reconciliation or focus restoration. Repetition is inert.
    pub(crate) fn teardown(&mut self) {
        self.pending_focus.clear();
        lifecycle::release_all(&mut self.entries);
    }
}

impl<P: ClosingPopup, U> Drop for PopupHierarchy<P, U> {
    fn drop(&mut self) {
        self.teardown();
    }
}

#[cfg(test)]
impl<P: ClosingPopup, U> PopupHierarchy<P, U> {
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn pending_focus_is_empty(&self) -> bool {
        self.pending_focus.is_empty()
    }
}

/// The popup at the ordinary-window boundary and that window's ID. Keeping both
/// names explicit prevents confusing the hierarchy root with its external owner;
/// this observation transfers neither ownership nor native lifetime guarantees.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HierarchyRoot<I> {
    pub(crate) popup_id: I,
    pub(crate) owner_id: I,
}

/// Walk live owner observations until a registered ordinary window is reached.
///
/// Each level queries the popup's owner before testing that owner's registration.
/// A missing popup skips the boundary query. Do not pre-collect links or combine
/// separate callers' queries: effects between them may change either observation.
pub(crate) fn find_root<I: Copy>(
    popup_id: I,
    mut owner_of: impl FnMut(I) -> Option<I>,
    mut is_ordinary_window: impl FnMut(I) -> bool,
) -> Option<HierarchyRoot<I>> {
    let mut current_popup_id = popup_id;

    loop {
        let owner_window_id = owner_of(current_popup_id)?;

        if is_ordinary_window(owner_window_id) {
            return Some(HierarchyRoot {
                popup_id: current_popup_id,
                owner_id: owner_window_id,
            });
        }

        current_popup_id = owner_window_id;
    }
}
