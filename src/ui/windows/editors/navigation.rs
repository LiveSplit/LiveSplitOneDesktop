//! Back and Forward within one editor window. The owner supplies destinations
//! and removes obsolete ones when its document changes. History contains no
//! editor snapshots, so traversing it cannot undo an edit or apply a draft.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;
pub use livesplit_gui::input::Navigation as Direction;
use livesplit_gui::input::NavigationAvailability;

/// Match Blink's session history limit, including the current destination.
/// A long-lived editor can visit the same few components indefinitely.
const MAX_ENTRIES: usize = 50;

/// Each stack ends at the nearest destination. The current view stays with
/// the editor so its latest selection and scroll offset are captured on exit.
pub struct History<D> {
    back: Vec<D>,
    forward: Vec<D>,
}

impl<D> Default for History<D> {
    fn default() -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
        }
    }
}

impl<D> History<D> {
    pub fn availability(&self) -> NavigationAvailability {
        NavigationAvailability {
            back: !self.back.is_empty(),
            forward: !self.forward.is_empty(),
        }
    }

    /// Announce the same directions that native commands can currently take.
    /// The window owns this description so a change of destination never needs
    /// to focus an extra widget to expose the new state.
    pub fn description(&self, lang: Lang) -> &'static str {
        let availability = self.availability();
        let label = match (availability.back, availability.forward) {
            (false, false) => Label::HistoryEmpty,
            (true, false) => Label::HistoryBack,
            (false, true) => Label::HistoryForward,
            (true, true) => Label::HistoryBoth,
        };
        resolve(label, lang)
    }

    /// Record leaving a view for a distinct, newly chosen destination.
    pub fn visit(&mut self, previous: D) {
        self.forward.clear();
        // Traversal transfers one visit between stacks. Only a new visit
        // can exceed the limit, after its obsolete forward branch is gone.
        if self.back.len() == MAX_ENTRIES - 1 {
            self.back.remove(0);
        }
        self.back.push(previous);
    }

    pub fn step(&mut self, direction: Direction, current: D) -> Option<D> {
        let (source, other) = match direction {
            Direction::Back => (&mut self.back, &mut self.forward),
            Direction::Forward => (&mut self.forward, &mut self.back),
        };
        let next = source.pop()?;
        other.push(current);
        Some(next)
    }

    /// Reconcile both branches after an edit. Dropping a removed view can
    /// bring two visits to the same destination together. Keep the nearer
    /// visit's context and skip any new neighbor equal to the current view.
    pub fn reconcile<K: Copy + Eq>(
        &mut self,
        current: K,
        mut destination: impl FnMut(&mut D) -> Option<K>,
    ) {
        for stack in [&mut self.back, &mut self.forward] {
            let mut last = current;
            // Walk nearest first so the next Back or Forward always moves.
            stack.reverse();
            stack.retain_mut(|entry| {
                let Some(key) = destination(entry) else {
                    return false;
                };
                if last == key {
                    return false;
                }
                last = key;
                true
            });
            stack.reverse();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Direction, History, MAX_ENTRIES};

    #[test]
    fn only_a_new_visit_evicts_the_oldest_destination() {
        let mut history = History::default();
        for previous in 0..MAX_ENTRIES {
            history.visit(previous);
        }
        for current in (2..=MAX_ENTRIES).rev() {
            assert_eq!(history.step(Direction::Back, current), Some(current - 1));
        }
        assert_eq!(history.step(Direction::Back, 1), None);
        for current in 1..MAX_ENTRIES {
            assert_eq!(history.step(Direction::Forward, current), Some(current + 1));
        }
        assert_eq!(history.step(Direction::Forward, MAX_ENTRIES), None);
    }
}
