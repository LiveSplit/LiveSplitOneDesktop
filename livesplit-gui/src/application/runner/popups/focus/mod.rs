//! Deferred popup-close queue operations and hierarchy interaction decisions.
//!
//! The popup hierarchy owns staged updates through DeferredPopupFocus and detaches
//! a snapshot at the runner's resolution boundary. Native queries/effects remain
//! injected; neither this queue nor the hierarchy selects a window-system policy.
//! This module does not create windows, choose popup content policy or schedule
//! wakes. IDs must identify the same popup throughout a query; callers provide live
//! hierarchy/native observations without reentering collection mutation. Resolution
//! callbacks may mutate their explicit context between updates, including queuing
//! new work separately from the owned snapshot being resolved.

use std::mem;
#[cfg(test)]
mod tests;

/// Staged blur decisions belonging to one runner. The vector stays private so
/// callers cannot bypass replacement/cancellation order or borrow it during
/// resolution. This owner has no custom destructor or native-resource dependency.
pub(crate) struct DeferredPopupFocus<I, U> {
    pending: Vec<(I, U)>,
}

impl<I, U> DeferredPopupFocus<I, U> {
    pub(crate) const fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    /// Detach before any interaction/apply callback. New decisions then enter a
    /// different vector, including if resolving this snapshot later unwinds.
    pub(crate) fn take_pending(&mut self) -> PopupFocusSnapshot<I, U> {
        PopupFocusSnapshot {
            pending: mem::take(&mut self.pending),
        }
    }

    /// Teardown invalidates every staged decision while retaining queue capacity.
    pub(crate) fn clear(&mut self) {
        self.pending.clear();
    }
}

impl<I: Copy + Eq, U> DeferredPopupFocus<I, U> {
    pub(crate) fn cancel(&mut self, window_id: I) {
        cancel(&mut self.pending, window_id);
    }

    pub(crate) fn defer(&mut self, window_id: I, update: U) {
        defer(&mut self.pending, window_id, update);
    }
}

// Native scenario assertions and portable ownership traces need read-only
// observations, never mutable access or a runtime vector compatibility API.
#[cfg(test)]
impl<I, U> DeferredPopupFocus<I, U> {
    pub(crate) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &(I, U)> {
        self.pending.iter()
    }
}

/// An owned batch resolved exactly once, independently of the live staging queue.
/// Keeping the drained vector owned preserves skipped/remaining payload release
/// when callbacks return or unwind; no update is cloned or retained elsewhere.
pub(crate) struct PopupFocusSnapshot<I, U> {
    pending: Vec<(I, U)>,
}

impl<I: Copy, U> PopupFocusSnapshot<I, U> {
    pub(crate) fn resolve<C>(
        self,
        context: &mut C,
        has_interaction: impl FnMut(&C, I) -> bool,
        apply: impl FnMut(&mut C, I, U),
    ) {
        resolve(context, self.pending, has_interaction, apply);
    }
}

/// Remove all stale updates for this popup, retaining unrelated updates in order.
pub(crate) fn cancel<I: Copy + Eq, U>(pending: &mut Vec<(I, U)>, window_id: I) {
    pending.retain(|(pending_id, _)| *pending_id != window_id);
}

/// Replace prior updates for this popup and move the latest decision to the tail.
fn defer<I: Copy + Eq, U>(pending: &mut Vec<(I, U)>, window_id: I, update: U) {
    cancel(pending, window_id);
    pending.push((window_id, update));
}

/// Resolve an already-detached snapshot against fresh interaction observations.
///
/// The runner chooses when to detach, so callback-generated updates belong to
/// its next batch. Earlier applies can change the interaction seen by later
/// updates; precomputing decisions would change that ordering. Ownership also
/// preserves release of skipped/remaining updates, including callback unwinding.
fn resolve<C, I: Copy, U>(
    context: &mut C,
    pending: Vec<(I, U)>,
    mut has_interaction: impl FnMut(&C, I) -> bool,
    mut apply: impl FnMut(&mut C, I, U),
) {
    for (popup_window_id, update) in pending {
        if has_interaction(context, popup_window_id) {
            continue;
        }

        apply(context, popup_window_id, update);
    }
}

/// Query only the observations needed to keep this popup hierarchy open.
///
/// Owner focus is deliberately lazy for a missing root and sampled once otherwise.
/// Entry queries retain their short-circuit order: root, native focus, then pointer
/// presence only while the owner is focused. Callers retain platform-specific
/// native focus and pointer semantics; these callbacks do not cache their results.
pub(crate) fn has_interaction<P, I: Copy + Eq>(
    root_id: Option<I>,
    owner_focused: impl FnOnce() -> bool,
    popups: &[P],
    mut root_of: impl FnMut(&P) -> Option<I>,
    mut native_focused: impl FnMut(&P) -> bool,
    mut pointer_present: impl FnMut(&P) -> bool,
) -> bool {
    let Some(root_id) = root_id else {
        return false;
    };

    let owner_window_focused = owner_focused();

    popups.iter().any(|popup| {
        root_of(popup) == Some(root_id)
            // Consult the actual native focus state here rather than relying on the
            // ordering of popup focus events. That keeps OS-level app switches and
            // internal popup hierarchy focus transfers distinct.
            && (native_focused(popup)
                || (owner_window_focused && pointer_present(popup)))
    })
}
