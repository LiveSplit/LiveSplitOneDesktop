//! Tracks which live settings an editor can undo. The runtime owns the map
//! shown by the UI. Only the UI thread owns this session, and it must stay
//! attached to the same runtime instance through Apply, Cancel or close.

use crate::timer::commands::MainWindowCommandSink;
use livesplit_core::auto_splitting::{Runtime, settings::Map};
use std::sync::Arc;

/// Owns the undo boundary for the currently installed module. A private preview
/// needs no undo history because discarding its selection drops the whole runtime.
pub struct RunningSettings {
    runtime: Arc<Runtime<MainWindowCommandSink>>,
    undo: Option<Undo>,
}

struct Undo {
    /// What Cancel should restore, including changes observed from the module.
    before: Map,
    /// Last observed or successfully published map. Both snapshots are copy-on-write.
    observed: Map,
}

/// Atomically edit a live map. A concurrent tick may have changed unrelated
/// keys, so recompute from its snapshot before retrying. Return both snapshots
/// of a successful change; unloading and a no-op have nothing to undo.
pub fn update(
    runtime: &Runtime<MainWindowCommandSink>,
    mut change: impl FnMut(&Map) -> Map,
) -> Option<(Map, Map)> {
    loop {
        let live = runtime.settings_map()?;
        let next = change(&live);
        if next.is_unchanged(&live) {
            return None;
        }
        if runtime.set_settings_map_if_unchanged(&live, next.clone())? {
            return Some((live, next));
        }
    }
}

impl Undo {
    fn observe(&mut self, live: &Map) {
        if self.observed.is_unchanged(live) {
            return;
        }

        // A changed or removed key belongs to the module now, even if it was
        // originally edited here. Remember that as soon as we see it: if the
        // module later changes the key back, Cancel must still leave it alone.
        for (key, _) in self.observed.iter() {
            if live.get(key).is_none() {
                self.before.remove(key);
            }
        }
        for (key, value) in live.iter() {
            if self.observed.get(key) != Some(value) {
                self.before.insert(key.into(), value.clone());
            }
        }
        self.observed = live.clone();
    }
}

impl RunningSettings {
    pub fn new(runtime: Arc<Runtime<MainWindowCommandSink>>) -> Self {
        Self {
            runtime,
            undo: None,
        }
    }

    pub fn runtime(&self) -> &Arc<Runtime<MainWindowCommandSink>> {
        &self.runtime
    }

    /// The undo history observes module writes but never supplies UI values.
    pub fn read(&mut self) -> Option<Map> {
        let live = self.runtime.settings_map()?;
        if let Some(undo) = &mut self.undo {
            undo.observe(&live);
        }
        Some(live)
    }

    pub fn edit(&mut self, change: impl Fn(&Map) -> Map) -> bool {
        let Some((before, after)) = update(&self.runtime, |live| {
            if let Some(undo) = &mut self.undo {
                undo.observe(live);
            }
            change(live)
        }) else {
            return false;
        };

        if let Some(undo) = &mut self.undo {
            undo.observed = after;
        } else {
            self.undo = Some(Undo {
                before,
                observed: after,
            });
        }

        true
    }

    pub fn accept(&mut self) {
        self.undo = None;
    }
}

impl Drop for RunningSettings {
    fn drop(&mut self) {
        let Some(undo) = &mut self.undo else {
            return;
        };

        // Cancel, closing the window and discarding this module selection all
        // relinquish the same edits. Check again at publication, since a tick
        // can land after the last visible refresh or even during cancellation.
        let restored = update(&self.runtime, |live| {
            undo.observe(live);
            if &undo.before == live {
                live.clone()
            } else {
                undo.before.clone()
            }
        });
        if restored.is_some() {
            // A save during editing may already have copied the live values
            // into the run. Subsequent saves must see the undo.
            self.runtime.store_settings();
        }
    }
}
