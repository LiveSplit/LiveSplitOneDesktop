//! Ordinary-window storage with paired logical/native identity publication.
//!
//! Native creation, reconciliation, focus and modal policy belong to the runner.
//! Callers keep resources on the UI thread and release popup descendants before
//! unpublishing or clearing an ordinary owner. An entry's native identity must
//! stay fixed while registered, including through mutable presentation borrows.
//! Completed mutations keep both indices consistent; bulk clear follows the
//! ordered release/unwind protocol rather than promising atomic Drop.

use std::{collections::HashMap, hash::Hash};

pub(crate) mod storage;

#[cfg(test)]
mod tests;

/// Immutable registration identity, independent of native resources and policy.
/// Implementations must return the same ID throughout an entry's registration.
pub(crate) trait RegisteredWindow {
    type NativeId: Copy + Eq + Hash;

    fn native_id(&self) -> Self::NativeId;
}

/// Owns both indices without exposing their independent mutation. Generic keys
/// and identity-bearing values let lifetime/identity tests avoid native windows.
pub(crate) struct WindowRegistry<K, W: RegisteredWindow> {
    windows: HashMap<K, W>,
    native_ids: HashMap<W::NativeId, K>,
}

impl<K, W: RegisteredWindow> Default for WindowRegistry<K, W> {
    fn default() -> Self {
        Self {
            windows: HashMap::new(),
            native_ids: HashMap::new(),
        }
    }
}

impl<K: Copy + Eq + Hash, W: RegisteredWindow> WindowRegistry<K, W> {
    /// Reject either duplicate identity before changing storage, returning the
    /// incoming value so the caller controls its lifetime on registration failure.
    pub(crate) fn insert(&mut self, key: K, window: W) -> Result<(), W> {
        let id = window.native_id();

        if self.windows.contains_key(&key) || self.native_ids.contains_key(&id) {
            return Err(window);
        }

        self.native_ids.insert(id, key);
        self.windows.insert(key, window);
        Ok(())
    }

    pub(crate) fn get(&self, key: &K) -> Option<&W> {
        self.windows.get(key)
    }

    /// Presentation state may change, but callers must retain the native identity.
    pub(crate) fn get_mut(&mut self, key: &K) -> Option<&mut W> {
        self.windows.get_mut(key)
    }

    pub(crate) fn key_for_native(&self, id: W::NativeId) -> Option<K> {
        self.native_ids.get(&id).copied()
    }

    pub(crate) fn contains_native(&self, id: W::NativeId) -> bool {
        self.native_ids.contains_key(&id)
    }

    /// Queued actions must identify the current native instance as well as its
    /// logical key; a newly opened editor can reuse the key of a closed editor.
    pub(crate) fn is_current(&self, key: K, id: W::NativeId) -> bool {
        self.windows
            .get(&key)
            .is_some_and(|window| window.native_id() == id)
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &K> {
        self.windows.keys()
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &W> {
        self.windows.values()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&K, &W)> {
        self.windows.iter()
    }

    /// Mutable iteration carries the same stable-identity obligation as get_mut.
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut W)> {
        self.windows.iter_mut()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Close descendants while the owner is still published, then unlink both
    /// identities. The returned state keeps native resources alive through focus
    /// restoration; its caller releases it before synchronizing modal enablement.
    pub(crate) fn remove(&mut self, key: &K, close_descendants: impl FnOnce(&W)) -> Option<W> {
        let removed = storage::take(&mut self.windows, key, close_descendants);

        if let Some(window) = &removed {
            self.native_ids.remove(&window.native_id());
        }

        removed
    }

    /// Resource-only teardown retains map allocations and bypasses focus/content
    /// hooks. Popup storage must release before ordinary owners or their index.
    pub(crate) fn clear(&mut self, clear_popups: impl FnOnce()) {
        storage::clear(&mut self.windows, &mut self.native_ids, clear_popups);
    }
}
