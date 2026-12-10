//! Synchronizes the path field, module-provided settings and editor controls.
//! The selected runtime owns its live map. Only matching settings may be displayed
//! while a manual path change is debounced or its replacement is prepared.

use crate::{
    localization::Label,
    timer::auto_splitter::draft::ModuleDraft,
    ui::{
        auto_splitter_form::{
            AUTO_SPLITTER_SETTINGS_POLL_INTERVAL, AutoSplitterSettingsSyncResult,
        },
        editor_controls::sync_text_input,
        windows::editors::splits::{
            AUTO_SPLITTER_PATH_EDIT_DEBOUNCE, auto_splitter::AutoSplitterEdit,
        },
    },
};
use livesplit_core::{
    Run, StoredAutoSplitterSettings, auto_splitting::settings::Value as AutoSplitterSettingValue,
};
use livesplit_gui::file_chooser::FileChooser;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

impl AutoSplitterEdit<'_> {
    /// The chooser for an auto splitter module, starting at the selected one.
    pub fn auto_splitter_chooser(&self) -> FileChooser {
        FileChooser::open(self.resolve(Label::ChooseAutoSplitterTitle))
            .filter(self.resolve(Label::WebAssemblyModules), &["wasm"])
            .filter(self.resolve(Label::AllFiles), &["*"])
            .initial_path(self.selected_auto_splitter_path().as_deref())
    }

    /// Show the module the user chose in the path field.
    pub fn select_auto_splitter(&mut self, path: &Path) {
        sync_text_input(&self.state.auto_splitter_path, &path.to_string_lossy());
    }

    pub fn sync_auto_splitter_selected_path(&mut self) -> bool {
        let selected_path = self.selected_auto_splitter_path();
        let changed = self.state.auto_splitter_settings.selected_path != selected_path;

        if !changed {
            return false;
        }

        if selected_path.is_none() {
            self.deactivate_auto_splitter();
            return true;
        }

        self.state.auto_splitter_settings.selected_path = selected_path;
        // Typing a new selection supersedes any in-flight download/compile.
        // Its private runtime remains gated even if blocking work finishes later.
        self.state.catalog.cancel();
        self.state.catalog.confirm_enabled.set(false);

        // A settings surface is meaningful only for the module that produced
        // it. Remove the old controls as soon as the text changes rather than
        // displaying stale settings while a manually entered path is being
        // debounced or prepared in the background.
        self.state.auto_splitter_settings.clear();
        self.state.auto_splitter_path_edit_deadline =
            Some(Instant::now() + AUTO_SPLITTER_PATH_EDIT_DEBOUNCE);
        true
    }

    /// Take the selected path once its typing debounce expires. A picker or a
    /// later selection cancels the deadline before it can start stale work.
    pub fn take_due_auto_splitter_path(&mut self, now: Instant) -> Option<PathBuf> {
        if self
            .state
            .auto_splitter_path_edit_deadline
            .is_none_or(|apply_at| now < apply_at)
        {
            return None;
        }

        self.state.auto_splitter_path_edit_deadline = None;
        self.selected_auto_splitter_path()
    }

    pub fn sync_auto_splitter_settings_from_runtime(&mut self) -> AutoSplitterSettingsSyncResult {
        if self.state.auto_splitter_settings.selected_path
            != self.state.auto_splitter_settings.active_runtime_path
        {
            return AutoSplitterSettingsSyncResult::default();
        }

        self.state.auto_splitter_settings.sync(
            &mut self.state.module,
            self.state.language.get(),
            self.state.appearance.get(),
        )
    }

    pub fn apply_live_auto_splitter_selection(
        &mut self,
        auto_splitter_path: Option<PathBuf>,
    ) -> bool {
        let path_text = auto_splitter_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        sync_text_input(&self.state.auto_splitter_path, &path_text);
        self.state.auto_splitter_path_edit_deadline = None;
        self.state.auto_splitter_settings.active_runtime_path = auto_splitter_path.clone();
        self.state.auto_splitter_settings.selected_path = auto_splitter_path;
        self.state.next_auto_splitter_settings_poll_at = Instant::now();

        let runtime_sync = self.sync_auto_splitter_settings_from_runtime();

        if runtime_sync.structure_changed {
            self.refresh_auto_splitter_settings_panel();
        }

        self.refresh_catalog(self.state.language.get());
        runtime_sync.changed()
    }

    pub fn refresh_auto_splitter_settings_panel(&mut self) {
        // Replacement captures the owner's current panel styles. Existing text
        // models retain their own styles and editing history through this call.
        self.state.auto_splitter_settings.refresh_panel(
            &self.state.language,
            self.state.appearance.get(),
            &self.state.controls,
        );
    }

    pub fn apply_active_auto_splitter_setting_change(
        &mut self,
        key: &str,
        value: AutoSplitterSettingValue,
    ) -> bool {
        // Even an edit back to today's default is explicit. A later module
        // version may supply a different default for untouched entries.
        self.state.module.set(key, value);
        self.refresh_after_settings_edit();
        true
    }

    pub fn set_section_enabled(&mut self, heading: &str, enabled: bool) -> bool {
        let changed = self.state.module.set_section_enabled(heading, enabled);
        self.refresh_after_settings_edit() || changed
    }

    pub fn reset_active_auto_splitter_settings(&mut self) -> bool {
        if self.state.auto_splitter_settings.settings_map.is_empty() {
            return false;
        }

        self.state.module.reset();
        self.refresh_after_settings_edit();
        true
    }

    fn refresh_after_settings_edit(&mut self) -> bool {
        let sync = self.sync_auto_splitter_settings_from_runtime();
        if sync.structure_changed {
            self.refresh_auto_splitter_settings_panel();
        }
        sync.changed()
    }

    /// Read the module even when the path field is halfway through a manual
    /// edit. Its visible controls may already have been cleared at that point.
    pub fn active_settings(&mut self) -> Option<StoredAutoSplitterSettings> {
        let path = self
            .state
            .auto_splitter_settings
            .active_runtime_path
            .as_ref()?;
        let mut settings = StoredAutoSplitterSettings::new();
        settings.set_script_path(Some(path.to_string_lossy().into_owned()));
        if let Some(map) = self.state.module.settings() {
            settings.set_settings_map(map);
        }
        Some(settings)
    }

    pub fn stored_auto_splitter_settings_snapshot(&mut self) -> StoredAutoSplitterSettings {
        if let Some(settings) = self.active_settings() {
            return settings;
        }

        // The absence of a path disables the module on reopen. Keep its last
        // map so deliberately reactivating it can recover the user's choices.
        let mut settings = self
            .state
            .catalog
            .inactive_settings
            .clone()
            .unwrap_or_default();
        settings.set_script_path(None::<String>);
        settings
    }

    pub fn apply_auto_splitter_settings_to_run(&mut self, run: &mut Run) {
        if !matches!(self.state.module, ModuleDraft::Unloaded) {
            run.set_stored_auto_splitter_settings(&self.stored_auto_splitter_settings_snapshot());
        }
    }

    pub fn sync_auto_splitter_settings_from_controls(&mut self) -> bool {
        let Some((key, value)) = self.state.auto_splitter_settings.pending_change() else {
            return false;
        };

        self.apply_active_auto_splitter_setting_change(&key, value)
    }

    pub fn selected_auto_splitter_path(&self) -> Option<PathBuf> {
        let path = self.state.auto_splitter_path.text();
        let path = path.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    }

    pub fn poll_auto_splitter_settings(&mut self, now: Instant, visible: bool) -> bool {
        if !self.state.should_poll_auto_splitter_settings(visible)
            || now < self.state.next_auto_splitter_settings_poll_at
        {
            return false;
        }

        // Auto splitters are free to update their settings map from their own
        // tick loop, independent of any editor interaction. Polling the live
        // runtime while the Auto Splitter tab is visible keeps those external
        // changes in sync without forcing every generic input path in the
        // splits editor to perform the runtime check.
        self.state.next_auto_splitter_settings_poll_at = now + AUTO_SPLITTER_SETTINGS_POLL_INTERVAL;

        let runtime_sync = self.sync_auto_splitter_settings_from_runtime();

        if runtime_sync.structure_changed {
            self.refresh_auto_splitter_settings_panel();
        }

        runtime_sync.changed()
    }
}
