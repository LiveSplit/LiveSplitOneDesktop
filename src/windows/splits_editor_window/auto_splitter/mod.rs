//! Owns the auto-splitter editor feature's state, tab assembly and caller-facing
//! contracts. Runtime implementation and run-editor mutations remain outside the
//! view builders. Callers keep widget handles on the UI thread and associate live
//! settings with the selected module through the existing workflow below.

use std::{path::PathBuf, sync::Arc};

use livesplit_core::auto_splitting::settings::{
    Map as AutoSplitterSettingsMap, Widget as AutoSplitterSettingsWidget,
};
use livesplit_gui::{
    theme::Appearance,
    widgets::{ButtonEnabledHandle, Card, Column, WidgetSlot, WidgetSlotHandle},
};

use super::SplitsEditorAction;
pub(super) use binding::AutoSplitterSettingBinding;
pub(super) use panel::build_auto_splitter_settings_panel_content;
pub(super) use text::{
    AutoSplitterSettingTextChrome, auto_splitter_compact_text_input_handle,
    auto_splitter_setting_text_input_handle,
};

mod binding;
pub(super) mod catalog;
mod file_dialogs;
mod panel;
mod text;
mod values;
mod workflow;

#[cfg(test)]
mod presentation_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_setting_tests;

// The auto splitter tab is the other major self-contained feature area in this
// window: it owns runtime-backed editor state, settings binding reuse, the
// path-picker controls, and the reconstruction of the runtime's flat settings
// list into a nested disclosure UI. The window shell coordinates tabs, while this
// component keeps the runtime's values and the controls that edit them together.

pub(super) struct AutoSplitterSettingsEditor {
    pub(super) active_runtime_path: Option<PathBuf>,
    pub(super) selected_path: Option<PathBuf>,
    pub(super) settings_widgets: Arc<Vec<AutoSplitterSettingsWidget>>,
    pub(super) settings_map: AutoSplitterSettingsMap,
    pub(super) bindings: Vec<AutoSplitterSettingBinding>,
    pub(super) settings_panel: WidgetSlotHandle<SplitsEditorAction>,
    pub(super) reset_enabled: ButtonEnabledHandle,
}

impl AutoSplitterSettingsEditor {
    pub(super) fn new(active_runtime_path: Option<PathBuf>) -> Self {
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
            settings_panel: WidgetSlotHandle::new(Column::new()),
        }
    }

    pub(super) fn clear(&mut self) {
        self.settings_widgets = Arc::new(Vec::new());
        self.settings_map = AutoSplitterSettingsMap::new();
        self.bindings.clear();
        self.reset_enabled.set(false);
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct AutoSplitterSettingsSyncResult {
    pub(super) structure_changed: bool,
    pub(super) values_changed: bool,
}

impl AutoSplitterSettingsSyncResult {
    pub(super) fn changed(self) -> bool {
        self.structure_changed || self.values_changed
    }
}

pub(super) fn build_auto_splitter_editor_content(
    settings_panel: WidgetSlotHandle<SplitsEditorAction>,
    catalog: &catalog::AutoSplitterSelection,
    appearance: Appearance,
) -> Card<SplitsEditorAction> {
    super::build_scrollable_splits_editor_tab(
        Column::new()
            .spacing(16.0)
            .push(catalog.build())
            .push(WidgetSlot::new(settings_panel)),
        appearance,
    )
}
