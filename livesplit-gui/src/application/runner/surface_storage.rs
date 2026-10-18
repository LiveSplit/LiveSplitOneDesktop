//! Existing bulk collection clearing for suspension and surface destruction.
//!
//! The caller supplies its UI-thread window/index/popup collections. This module
//! does not own them, clear pending focus updates, run normal popup-close callbacks
//! or implement implicit Runner destruction. Keep its observed clear order separate
//! from native parent/resource lifetime: parent-first clearing does not establish
//! safety, and the recorded bulk-lifecycle question remains unresolved.

use std::collections::HashMap;

#[cfg(test)]
mod tests;

pub(super) fn clear<K, W, I, V, P>(
    windows: &mut HashMap<K, W>,
    window_ids: &mut HashMap<I, V>,
    popups: &mut Vec<P>,
) {
    // Share the original sequence so the two native lifecycle callbacks cannot
    // drift. These clears retain allocations and bypass normal closure; changing
    // that behavior or using this for implicit Drop needs its own lifetime review.
    windows.clear();
    window_ids.clear();
    popups.clear();
}
