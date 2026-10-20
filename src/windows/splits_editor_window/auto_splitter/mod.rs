//! Owns the auto-splitter editor feature's state, tab assembly and caller-facing
//! contracts. Runtime implementation and run-editor mutations remain outside the
//! view builders. Callers keep widget handles on the UI thread and associate live
//! settings with the selected module through the existing workflow below.

mod command;
use crate::{localization, localization::Label, windows::splits_editor_window::layout};
pub use command::AutoSplitterCommand;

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
pub use binding::AutoSplitterSettingBinding;
use livesplit_core::{SharedTimer, auto_splitting};
use livesplit_gui::widgets::TextInputHandle;
pub use panel::build_auto_splitter_settings_panel_content;
use std::time::Instant;
pub use text::{
    AutoSplitterSettingTextChrome, auto_splitter_compact_text_input_handle,
    auto_splitter_setting_text_input_handle,
};

mod binding;
pub mod catalog;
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

pub struct AutoSplitterSettingsEditor {
    pub active_runtime_path: Option<PathBuf>,
    pub selected_path: Option<PathBuf>,
    pub settings_widgets: Arc<Vec<AutoSplitterSettingsWidget>>,
    pub settings_map: AutoSplitterSettingsMap,
    pub bindings: Vec<AutoSplitterSettingBinding>,
    pub settings_panel: WidgetSlotHandle<SplitsEditorAction>,
    pub reset_enabled: ButtonEnabledHandle,
}

impl AutoSplitterSettingsEditor {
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
            settings_panel: WidgetSlotHandle::new(Column::new()),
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

pub fn build_auto_splitter_editor_content(
    settings_panel: WidgetSlotHandle<SplitsEditorAction>,
    catalog: &catalog::AutoSplitterSelection,
    appearance: Appearance,
) -> Card<SplitsEditorAction> {
    layout::build_scrollable_splits_editor_tab(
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
pub struct AutoSplitterEditor {
    pub catalog: catalog::AutoSplitterSelection,
    pub auto_splitter_path: TextInputHandle<AutoSplitterSettingTextChrome>,
    pub active_auto_splitting_runtime: Arc<auto_splitting::Runtime<MainWindowCommandSink>>,
    pub timer: SharedTimer,
    pub auto_splitter_settings: AutoSplitterSettingsEditor,
    pub next_auto_splitter_settings_poll_at: Instant,
    pub auto_splitter_path_edit_deadline: Option<Instant>,
    pub language: super::LanguageHandle,
    pub appearance: super::AppearanceHandle,
    pub popups: livesplit_gui::PopupCommandProducer,
}

/// A bounded core-editor borrow for auto-splitter operations. No metadata widget
/// or shell reference enters it: discovery receives a game-name value explicitly.
pub struct AutoSplitterEdit<'a> {
    state: &'a mut AutoSplitterEditor,
    editor: &'a mut super::RunEditor,
}

impl AutoSplitterEditor {
    pub fn edit<'a>(&'a mut self, editor: &'a mut super::RunEditor) -> AutoSplitterEdit<'a> {
        AutoSplitterEdit {
            state: self,
            editor,
        }
    }

    pub fn should_poll_auto_splitter_settings(&self, visible: bool) -> bool {
        visible
            && self.auto_splitter_settings.active_runtime_path.is_some()
            && self.auto_splitter_settings.selected_path
                == self.auto_splitter_settings.active_runtime_path
    }
}

impl AutoSplitterEdit<'_> {
    fn resolve(&self, label: Label) -> &'static str {
        localization::resolve(label, self.state.language.get())
    }
}
