//! Shared form for the settings published by a selected auto-splitter.
//! The splits editor and the running-module window supply their own button
//! actions and apply a draft only after verifying the runtime they opened with.

pub mod binding;
mod controls;
pub mod file_dialogs;
pub mod panel;
pub mod style;
#[cfg(test)]
mod tests;
pub mod text;
pub mod values;

use livesplit_core::auto_splitting::settings::{
    Map as AutoSplitterSettingsMap, Widget as AutoSplitterSettingsWidget,
};
use livesplit_gui::widgets::{ButtonEnabledHandle, Column, SlotHandle};
use std::{path::PathBuf, sync::Arc, time::Duration};

pub use binding::AutoSplitterSettingBinding;
pub use panel::build_auto_splitter_settings_panel_content;
pub use text::{
    AutoSplitterSettingTextChrome, auto_splitter_compact_text_input_handle,
    auto_splitter_setting_text_input_handle,
};

/// UI polling interval for the module's dynamically published settings.
pub const AUTO_SPLITTER_SETTINGS_POLL_INTERVAL: Duration = Duration::from_millis(100);

pub struct AutoSplitterSettingsEditor<A> {
    pub active_runtime_path: Option<PathBuf>,
    pub selected_path: Option<PathBuf>,
    pub settings_widgets: Arc<Vec<AutoSplitterSettingsWidget>>,
    pub settings_map: AutoSplitterSettingsMap,
    pub bindings: Vec<AutoSplitterSettingBinding>,
    pub settings_panel: SlotHandle<A>,
    pub reset_enabled: ButtonEnabledHandle,
}

impl<A: panel::SettingsButtons> AutoSplitterSettingsEditor<A> {
    pub fn new(active_runtime_path: Option<PathBuf>) -> Self {
        Self {
            selected_path: active_runtime_path.clone(),
            active_runtime_path,
            settings_widgets: Arc::new(Vec::new()),
            settings_map: AutoSplitterSettingsMap::new(),
            bindings: Vec::new(),
            reset_enabled: ButtonEnabledHandle::new(false),
            // Keep the auto splitter settings in their own widget slot so live
            // runtime map changes can update the existing controls in place
            // without rebuilding the rest of the splits editor and dropping
            // focus in unrelated fields.
            settings_panel: SlotHandle::new(Column::new()),
        }
    }

    pub fn clear(&mut self) {
        self.settings_widgets = Arc::new(Vec::new());
        self.settings_map = AutoSplitterSettingsMap::new();
        self.bindings.clear();
        self.reset_enabled.set(false);
    }
}

#[derive(Clone, Copy, Default)]
pub struct AutoSplitterSettingsSyncResult {
    pub structure_changed: bool,
    pub values_changed: bool,
}

impl AutoSplitterSettingsSyncResult {
    pub fn changed(self) -> bool {
        self.structure_changed || self.values_changed
    }
}
