//! Removed-window lifetime across focus policy and modal updates.
//!
//! The registry first closes descendants and unlinks both owner identities;
//! the caller then ends that borrow and
//! supplies the same UI-thread receiver and native operations. This module owns only
//! the removed value's protocol, not focus selection or content-specific popup closure,
//! native destruction or implicit Runner Drop. Callbacks run at most once, in order;
//! their native policy stays in the caller, without cloning window handles.

#[cfg(test)]
mod tests;

pub(crate) fn finish<C, W>(
    receiver: &mut C,
    removed: Option<W>,
    restore_focus: impl FnOnce(&C, &W),
    sync_modal: impl FnOnce(&C),
) {
    if let Some(window) = removed {
        // Keep the already-unlinked state alive through native focus policy,
        // but release it before modal enablement observes the surviving registry.
        // The block also preserves destruction if focus restoration unwinds.
        restore_focus(receiver, &window);
    }

    // Synchronize modal state even when the key was already missing.
    sync_modal(receiver);
}
