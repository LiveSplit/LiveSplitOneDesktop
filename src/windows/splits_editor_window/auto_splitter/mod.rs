//! Owns the auto-splitter editor feature's state, tab assembly and caller-facing
//! contracts. Runtime implementation and run-editor mutations remain outside the
//! view builders. Callers keep widget handles on the UI thread and associate live
//! settings with the selected module through the existing workflow below.

mod command;
pub(super) use command::AutoSplitterCommand;

use std::{path::PathBuf, sync::Arc};

use livesplit_core::auto_splitting::settings::{
    Map as AutoSplitterSettingsMap, Widget as AutoSplitterSettingsWidget,
};
use livesplit_gui::{
    theme::Appearance,
    widgets::{ButtonEnabledHandle, Card, Column, WidgetSlot, WidgetSlotHandle},
};

use crate::{
    timer_command_sink::MainWindowCommandSink,
    windows::splits_editor_window::action::SplitsEditorAction,
};
pub(super) use binding::AutoSplitterSettingBinding;
use livesplit_core::{SharedTimer, auto_splitting};
use livesplit_gui::widgets::TextInputHandle;
pub(super) use panel::build_auto_splitter_settings_panel_content;
use std::time::Instant;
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
    super::layout::build_scrollable_splits_editor_tab(
        Column::new()
            .spacing(16.0)
            .push(catalog.build())
            .push(WidgetSlot::new(settings_panel)),
        appearance,
    )
}

/// Catalog, path and settings state for the editor's selected module. Runtime and
/// timer handles retain their existing UI-thread adoption/publication contract;
/// presentation readers are injected and cannot retain the application.
pub(super) struct AutoSplitterEditor {
    pub(super) catalog: catalog::AutoSplitterSelection,
    pub(super) auto_splitter_path: TextInputHandle<AutoSplitterSettingTextChrome>,
    pub(super) active_auto_splitting_runtime: Arc<auto_splitting::Runtime<MainWindowCommandSink>>,
    pub(super) timer: SharedTimer,
    pub(super) auto_splitter_settings: AutoSplitterSettingsEditor,
    pub(super) next_auto_splitter_settings_poll_at: Instant,
    pub(super) auto_splitter_path_edit_deadline: Option<Instant>,
    pub(super) language: super::LanguageHandle,
    pub(super) appearance: super::AppearanceHandle,
    pub(super) popups: livesplit_gui::PopupCommandProducer,
}

/// A bounded core-editor borrow for auto-splitter operations. No metadata widget
/// or shell reference enters it: discovery receives a game-name value explicitly.
pub(super) struct AutoSplitterEdit<'a> {
    state: &'a mut AutoSplitterEditor,
    editor: &'a mut super::RunEditor,
}

impl AutoSplitterEditor {
    pub(super) fn edit<'a>(&'a mut self, editor: &'a mut super::RunEditor) -> AutoSplitterEdit<'a> {
        AutoSplitterEdit {
            state: self,
            editor,
        }
    }
    pub(super) fn should_poll_auto_splitter_settings(&self, visible: bool) -> bool {
        visible
            && self.auto_splitter_settings.active_runtime_path.is_some()
            && self.auto_splitter_settings.selected_path
                == self.auto_splitter_settings.active_runtime_path
    }
}

impl AutoSplitterEdit<'_> {
    fn resolve(&self, label: crate::localization::Label) -> &'static str {
        crate::localization::resolve(label, self.state.language.get())
    }
}
