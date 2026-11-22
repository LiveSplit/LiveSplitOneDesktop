//! Owns the editor's selection and pending settings. The timer's current module
//! keeps running until the application accepts the edited run. A replacement
//! belongs to this draft and its command sink stays gated until adoption.

use crate::{
    timer::auto_splitter::prepared::PreparedAutoSplitter, timer_command_sink::MainWindowCommandSink,
};
use livesplit_core::auto_splitting::{
    Runtime,
    settings::{Map, Value, Widget},
};
use std::sync::Arc;

/// The timer's module selection after OK accepts the run. A prepared
/// replacement still has a gated sink until its owner activates it.
pub enum AcceptedAutoSplitter {
    KeepCurrent,
    Disable,
    Activate(PreparedAutoSplitter),
}

#[derive(Default)]
pub enum ModuleDraft {
    /// No module was running when the editor opened. Preserve the original
    /// splits payload verbatim, including settings from other timer frontends
    /// or an installation that could not be loaded.
    #[default]
    Unloaded,
    Disabled,
    Current {
        runtime: Arc<Runtime<MainWindowCommandSink>>,
        edits: SettingsEdits,
        // Map identity is cheap to compare. Keep the merged view so polling an
        // unchanged module after an edit does not copy entries every 100 ms.
        cached: Option<(Map, Map)>,
    },
    Prepared(PreparedAutoSplitter),
}

/// Untouched keys follow runtime updates. Reset explicitly removes *all* keys,
/// including module-owned ones that were never represented by a widget.
#[derive(Default)]
pub struct SettingsEdits {
    reset: bool,
    values: Map,
}

impl SettingsEdits {
    fn merge(&self, base: &Map) -> Map {
        if self.reset {
            return self.values.clone();
        }

        let mut result = base.clone();
        for (key, value) in self.values.iter() {
            result.insert(key.into(), value.clone());
        }

        result
    }

    fn publish(&self, runtime: &Runtime<MainWindowCommandSink>) {
        if !self.reset && self.values.is_empty() {
            return;
        }

        // A module may write between the read and publication. Reapply only the
        // user's choices to its latest map so unrelated writes survive OK.
        while let Some(old) = runtime.settings_map() {
            if runtime.set_settings_map_if_unchanged(&old, self.merge(&old)) != Some(false) {
                break;
            }
        }
    }
}

impl ModuleDraft {
    pub fn current(runtime: Arc<Runtime<MainWindowCommandSink>>) -> Self {
        Self::Current {
            runtime,
            edits: SettingsEdits::default(),
            cached: None,
        }
    }

    fn runtime(&self) -> Option<&Runtime<MainWindowCommandSink>> {
        match self {
            Self::Unloaded | Self::Disabled => None,
            Self::Current { runtime, .. } => Some(runtime),
            Self::Prepared(module) => Some(module.runtime()),
        }
    }

    pub fn widgets(&self) -> Option<Arc<Vec<Widget>>> {
        self.runtime()?.settings_widgets()
    }

    pub fn settings(&mut self) -> Option<Map> {
        let live = self.runtime()?.settings_map()?;
        let Self::Current { edits, cached, .. } = self else {
            return Some(live);
        };

        if let Some((base, merged)) = cached
            && base.is_unchanged(&live)
        {
            return Some(merged.clone());
        }

        let merged = edits.merge(&live);
        *cached = Some((live, merged.clone()));
        Some(merged)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.edit(|edits| edits.values.insert(key.into(), value));
    }

    pub fn reset(&mut self) {
        self.edit(|edits| {
            edits.reset = true;
            edits.values = Map::new();
        });
    }

    fn edit(&mut self, change: impl FnOnce(&mut SettingsEdits)) {
        match self {
            Self::Unloaded | Self::Disabled => {}
            Self::Current { edits, cached, .. } => {
                change(edits);
                *cached = None;
            }
            Self::Prepared(module) => {
                // Private previews can react to settings (and rebuild their
                // widgets) without sending commands to the running timer.
                let mut edits = SettingsEdits::default();
                change(&mut edits);
                edits.publish(module.runtime());
            }
        }
    }

    /// The settings window may outlive a document switch or module reload.
    /// Path equality is insufficient when two runs select the same file.
    pub fn applies_to(&self, active: &Arc<Runtime<MainWindowCommandSink>>) -> bool {
        matches!(self, Self::Current { runtime, .. } if Arc::ptr_eq(runtime, active) && runtime.settings_widgets().is_some())
    }

    /// Apply without replacing the run, and start the next group of edits
    /// against the same module instance so its timing state survives.
    pub fn apply_current(&mut self) {
        if let Self::Current {
            runtime,
            edits,
            cached,
        } = self
        {
            edits.publish(runtime);
            *edits = SettingsEdits::default();
            *cached = None;
        }
    }

    /// Called only after successful run replacement. Dropping the draft on
    /// any other close path leaves the original module and timer untouched.
    pub fn commit(self) -> AcceptedAutoSplitter {
        match self {
            Self::Current { runtime, edits, .. } => {
                edits.publish(&runtime);
                AcceptedAutoSplitter::KeepCurrent
            }
            Self::Prepared(module) => AcceptedAutoSplitter::Activate(module),
            Self::Unloaded => AcceptedAutoSplitter::KeepCurrent,
            Self::Disabled => AcceptedAutoSplitter::Disable,
        }
    }
}
