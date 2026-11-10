//! A bounded cache of shaped DirectWrite layouts, shared by a font
//! collection's paragraphs.
//!
//! Callers rebuild paragraphs freely (the layout renderer rebuilds every
//! label each frame, as SkParagraph's own paragraph cache made cheap), but
//! creating and measuring a DirectWrite layout costs tens of microseconds.
//! Paragraphs with the same text, shaping styles, placeholders, paragraph
//! settings and width share one immutable layout instead.
//!
//! The cache only stores entries; the paragraph module defines what makes two
//! layouts equal. Lookups take a precomputed hash and a predicate, so a hit
//! allocates nothing; keys are only built when a missing layout is inserted.
//! Eviction is first in, first out: the oldest entry goes once the cache is
//! full, regardless of use, which keeps bookkeeping off the hit path.

use std::{
    collections::{HashMap, VecDeque},
    rc::Rc,
};

/// How many layouts a collection keeps. A timer layout with its splits plus
/// the visible widgets of a few windows stay well below this; the bound keeps
/// changing text (a running timer) from growing the cache without limit.
const CAPACITY: usize = 256;

pub(crate) struct LayoutCache<K, V> {
    /// Entries by hash; colliding entries share a bucket.
    entries: HashMap<u64, Vec<(K, Rc<V>)>>,
    /// Hashes in insertion order, for eviction.
    order: VecDeque<u64>,
}

impl<K, V> Default for LayoutCache<K, V> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}

impl<K, V> LayoutCache<K, V> {
    /// The cached value whose key satisfies `matches` among those with `hash`.
    pub(crate) fn get(&self, hash: u64, matches: impl Fn(&K) -> bool) -> Option<Rc<V>> {
        self.entries
            .get(&hash)?
            .iter()
            .find(|(key, _)| matches(key))
            .map(|(_, value)| value.clone())
    }

    /// Remember `value` under `key`, evicting the oldest entry when full.
    pub(crate) fn insert(&mut self, hash: u64, key: K, value: Rc<V>) {
        if self.order.len() == CAPACITY
            && let Some(oldest) = self.order.pop_front()
            && let Some(bucket) = self.entries.get_mut(&oldest)
        {
            // Within a bucket, entries are also in insertion order.
            bucket.remove(0);
            if bucket.is_empty() {
                self.entries.remove(&oldest);
            }
        }

        self.entries.entry(hash).or_default().push((key, value));
        self.order.push_back(hash);
    }
}

#[cfg(test)]
mod tests {
    use super::{CAPACITY, LayoutCache};
    use std::rc::Rc;

    #[test]
    fn colliding_keys_stay_apart_and_the_oldest_entry_is_evicted() {
        let mut cache = LayoutCache::default();
        cache.insert(7, "a", Rc::new(1));
        cache.insert(7, "b", Rc::new(2));
        assert_eq!(cache.get(7, |key| *key == "b").as_deref(), Some(&2));
        assert_eq!(cache.get(7, |key| *key == "c"), None);

        for index in 0..CAPACITY - 1 {
            cache.insert(100 + index as u64, "filler", Rc::new(0));
        }
        assert_eq!(cache.get(7, |key| *key == "a"), None);
        assert_eq!(cache.get(7, |key| *key == "b").as_deref(), Some(&2));
    }
}
