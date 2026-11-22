//! Borrowed map mutations with descendant-before-owner release ordering.
//!
//! The caller owns registration and native policy. These helpers close descendants
//! before taking an owner and clear popup storage before ordinary resources; they
//! retain existing allocations and leave later collections untouched on unwind.

use std::{collections::HashMap, hash::Hash};

#[cfg(test)]
mod tests;

pub(crate) fn clear<K, W, I, V>(
    windows: &mut HashMap<K, W>,
    window_ids: &mut HashMap<I, V>,
    clear_popups: impl FnOnce(),
) {
    // A native parent must not disappear while a child still owns presentation
    // resources. Bulk release deliberately bypasses normal content/focus hooks.
    clear_popups();
    windows.clear();
    window_ids.clear();
}

/// Complete descendant cleanup before unpublishing an owner. A failed cleanup
/// leaves it stored and alive; accepted native-close and reconciliation paths use
/// this same boundary instead of relying on one caller to remember the ordering.
pub(crate) fn take<K: Eq + Hash, W>(
    windows: &mut HashMap<K, W>,
    key: &K,
    close_descendants: impl FnOnce(&W),
) -> Option<W> {
    if let Some(window) = windows.get(key) {
        close_descendants(window);
    }

    windows.remove(key)
}
