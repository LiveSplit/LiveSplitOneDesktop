//! Owns the editor's module selection. Settings always belong to the selected
//! runtime. A replacement previews them with timer commands gated until OK.

use crate::timer::{
    auto_splitter::{
        boolean,
        prepared::PreparedAutoSplitter,
        settings::{self, RunningSettings},
    },
    commands::MainWindowCommandSink,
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
    Current(RunningSettings),
    Prepared(PreparedAutoSplitter),
}

impl ModuleDraft {
    pub fn current(runtime: Arc<Runtime<MainWindowCommandSink>>) -> Self {
        Self::Current(RunningSettings::new(runtime))
    }

    fn runtime(&self) -> Option<&Runtime<MainWindowCommandSink>> {
        match self {
            Self::Unloaded | Self::Disabled => None,
            Self::Current(settings) => Some(settings.runtime()),
            Self::Prepared(module) => Some(module.runtime()),
        }
    }

    pub fn widgets(&self) -> Option<Arc<Vec<Widget>>> {
        self.runtime()?.settings_widgets()
    }

    pub fn settings(&mut self) -> Option<Map> {
        if let Self::Current(settings) = self {
            settings.read()
        } else {
            self.runtime()?.settings_map()
        }
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.edit(|live| {
            let mut next = live.clone();
            if live.get(key) != Some(&value) {
                next.insert(key.into(), value.clone());
            }
            next
        });
    }

    pub fn reset(&mut self) {
        self.edit(|_| Map::new());
    }

    /// Resolve the heading by key against the selected module at activation.
    /// Each retry compares defaults and overrides with the latest live map,
    /// so the module sees every changed switch together and keeps other writes.
    pub fn set_section_enabled(&mut self, heading: &str, enabled: bool) -> bool {
        let Some(widgets) = self.widgets() else {
            return false;
        };
        self.edit(|live| {
            boolean::set_section(
                live,
                widgets
                    .iter()
                    .map(|widget| (widget.key.as_ref(), &widget.kind)),
                heading,
                enabled,
            )
        })
    }

    fn edit(&mut self, change: impl Fn(&Map) -> Map) -> bool {
        match self {
            Self::Current(settings) => settings.edit(change),
            Self::Prepared(module) => settings::update(module.runtime(), change).is_some(),
            Self::Unloaded | Self::Disabled => false,
        }
    }

    /// The settings window may outlive a document switch or module reload.
    /// Path equality is insufficient when two runs select the same file.
    pub fn applies_to(&self, active: &Arc<Runtime<MainWindowCommandSink>>) -> bool {
        matches!(
            self,
            Self::Current(settings)
                if Arc::ptr_eq(settings.runtime(), active)
                    && active.settings_widgets().is_some()
        )
    }

    /// Apply starts a new undo boundary. The module already has the edits.
    pub fn apply_current(&mut self) {
        if let Self::Current(settings) = self {
            settings.accept();
        }
    }

    /// Accept the selection only after the application has replaced the run.
    pub fn commit(self) -> AcceptedAutoSplitter {
        match self {
            Self::Current(mut settings) => {
                settings.accept();
                AcceptedAutoSplitter::KeepCurrent
            }
            Self::Prepared(module) => AcceptedAutoSplitter::Activate(module),
            Self::Unloaded => AcceptedAutoSplitter::KeepCurrent,
            Self::Disabled => AcceptedAutoSplitter::Disable,
        }
    }
}
