//! Popup input-target selection, forwarding and post-input update sequencing.
//!
//! The runner supplies identity/content queries and all native effects. This
//! module neither creates windows nor handles owner-window fallback, popup focus
//! or frame scheduling. Identity/ownership links must be stable, unique and
//! acyclic during selection. Callbacks run synchronously with sequential context
//! borrows; applying an update may remove the target before later effects query it.

use crate::popup::PopupUpdate;

#[cfg(test)]
mod tests;

/// Follow the latest focusable direct child until no deeper eligible child exists.
///
/// Scan the live slice at each level, preserving owner-before-eligibility queries
/// and ignoring branches beneath an ineligible child. This retains the runner's
/// existing acyclic-hierarchy requirement without allocating a traversal snapshot.
pub(crate) fn topmost_focusable_descendant<P, I: Copy + Eq>(
    popups: &[P],
    owner_window_id: I,
    mut id: impl FnMut(&P) -> I,
    mut owner_of: impl FnMut(&P) -> I,
    mut wants_focus: impl FnMut(&P) -> bool,
) -> Option<I> {
    let mut current_owner = owner_window_id;
    let mut target = None;

    loop {
        let next = popups
            .iter()
            .rev()
            .find(|popup| owner_of(popup) == current_owner && wants_focus(popup))
            .map(&mut id);

        let Some(next) = next else {
            return target;
        };

        target = Some(next);
        current_owner = next;
    }
}

/// A selected target consumes owner input even when its content reports no effect.
///
/// Event ownership stays in the handler closure: keyboard can remain borrowed,
/// while an owned IME event is consumed at dispatch or released on missing target.
/// Finishing is separate so modifiers retain their apply-only completion behavior.
pub(crate) fn forward<C, I: Copy>(
    context: &mut C,
    target: Option<I>,
    handle: impl FnOnce(&mut C, I) -> PopupUpdate,
    finish: impl FnOnce(&mut C, I, PopupUpdate),
) -> bool {
    let Some(popup_window_id) = target else {
        return false;
    };

    let update = handle(context, popup_window_id);
    finish(context, popup_window_id, update);
    true
}

/// Owner-focused lists observe modifiers without consuming the owner's copy.
/// The editor and its container still need Shift/Ctrl state for the key that
/// eventually dismisses the list, including backward Tab and selection changes.
pub(crate) fn forward_modifiers<C, I: Copy>(
    context: &mut C,
    target: Option<I>,
    retains_owner_focus: impl FnOnce(&C, I) -> bool,
    handle: impl FnOnce(&mut C, I) -> PopupUpdate,
    finish: impl FnOnce(&mut C, I, PopupUpdate),
) -> bool {
    let Some(target) = target else {
        return false;
    };

    let shared = retains_owner_focus(context, target);
    forward(context, Some(target), handle, finish);
    !shared
}

/// Apply input effects before refreshing caret, IME and cursor state in that order.
///
/// Applying can close the popup, so the caret callback must freshly query target
/// existence. The other synchronization hooks still run for a removed target and
/// keep their existing missing-window behavior in the runner. Only popup redraw
/// requests trigger the caret lookup; owner redraw/closure flags do not imply it.
pub(crate) fn finish_input_update<C, I: Copy>(
    context: &mut C,
    popup_window_id: I,
    update: PopupUpdate,
    apply: impl FnOnce(&mut C, I, PopupUpdate),
    reset_caret_if_present: impl FnOnce(&mut C, I),
    sync_ime: impl FnOnce(&mut C, I),
    sync_cursor: impl FnOnce(&mut C, I),
) {
    let redraw_popup = update.redraw_popup;
    apply(context, popup_window_id, update);

    if redraw_popup {
        reset_caret_if_present(context, popup_window_id);
    }

    sync_ime(context, popup_window_id);
    sync_cursor(context, popup_window_id);
}
