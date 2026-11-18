//! Synchronizes the path field, module-provided settings and editor controls.
//! The draft owns pending edits. Only matching module settings may be displayed
//! while a manual path change is debounced or its replacement is prepared.

use crate::{
    localization::Label,
    windows::splits_editor_window::{
        AUTO_SPLITTER_PATH_EDIT_DEBOUNCE, AUTO_SPLITTER_SETTINGS_POLL_INTERVAL,
        auto_splitter::{
            AutoSplitterEdit, AutoSplitterSettingBinding, AutoSplitterSettingsSyncResult,
            ModuleDraft, build_auto_splitter_settings_panel_content,
            file_dialogs::file_chooser_for_auto_splitter_filters,
            values::{
                auto_splitter_file_setting_display_value, auto_splitter_file_setting_value,
                explicit_auto_splitter_bool_setting_change,
                explicit_auto_splitter_text_setting_change,
            },
        },
        util::sync_text_input,
    },
};
use livesplit_core::{
    Run, StoredAutoSplitterSettings, auto_splitting::settings::Value as AutoSplitterSettingValue,
};
use livesplit_gui::file_chooser::FileChooser;
use std::{
    collections::HashMap,
    mem,
    path::{Path, PathBuf},
    sync::Arc,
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

        let widgets = self.state.module.widgets();
        let Some((settings_widgets, settings_map)) = widgets.zip(self.state.module.settings())
        else {
            let structure_changed = !self
                .state
                .auto_splitter_settings
                .settings_widgets
                .is_empty()
                || !self.state.auto_splitter_settings.settings_map.is_empty()
                || !self.state.auto_splitter_settings.bindings.is_empty();
            self.state.auto_splitter_settings.clear();

            return AutoSplitterSettingsSyncResult {
                structure_changed,
                values_changed: structure_changed,
            };
        };

        let widgets_changed = !Arc::ptr_eq(
            &self.state.auto_splitter_settings.settings_widgets,
            &settings_widgets,
        );

        let map_changed = !self
            .state
            .auto_splitter_settings
            .settings_map
            .is_unchanged(&settings_map);
        self.state
            .auto_splitter_settings
            .reset_enabled
            .set(!settings_map.is_empty());

        if !widgets_changed && !map_changed {
            return AutoSplitterSettingsSyncResult::default();
        }

        let previous_binding_order = self
            .state
            .auto_splitter_settings
            .bindings
            .iter()
            .map(|binding| binding.key().to_owned())
            .collect::<Vec<_>>();

        let mut structure_changed = previous_binding_order.len() != settings_widgets.len()
            || previous_binding_order
                .iter()
                .map(String::as_str)
                .ne(settings_widgets.iter().map(|widget| widget.key.as_ref()));

        let mut existing_bindings = mem::take(&mut self.state.auto_splitter_settings.bindings)
            .into_iter()
            .map(|binding| (binding.key().to_owned(), binding))
            .collect::<HashMap<_, _>>();
        let mut next_bindings = Vec::with_capacity(settings_widgets.len());

        for widget in settings_widgets.iter() {
            let key = widget.key.to_string();

            if let Some(mut binding) = existing_bindings.remove(&key) {
                match binding.sync_from_widget(widget, &settings_map) {
                    Some(panel_changed) => {
                        structure_changed |= panel_changed;
                        next_bindings.push(binding);
                    }
                    None => {
                        structure_changed = true;
                        next_bindings.push(AutoSplitterSettingBinding::from_widget(
                            widget,
                            &settings_map,
                            self.state.language.get(),
                            self.state.appearance.get(),
                        ));
                    }
                }
            } else {
                structure_changed = true;
                next_bindings.push(AutoSplitterSettingBinding::from_widget(
                    widget,
                    &settings_map,
                    self.state.language.get(),
                    self.state.appearance.get(),
                ));
            }
        }

        if !existing_bindings.is_empty() {
            structure_changed = true;
        }

        self.state.auto_splitter_settings.settings_widgets = settings_widgets.clone();
        self.state.auto_splitter_settings.settings_map = settings_map.clone();
        self.state.auto_splitter_settings.bindings = next_bindings;

        AutoSplitterSettingsSyncResult {
            structure_changed,
            values_changed: map_changed || widgets_changed,
        }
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
        self.state.auto_splitter_settings.settings_panel.set_child(
            build_auto_splitter_settings_panel_content(
                &self.state.auto_splitter_settings,
                self.state.language.clone(),
                self.state.appearance.get(),
                &self.state.popups,
            ),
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

    pub fn reset_active_auto_splitter_settings(&mut self) -> bool {
        if self.state.auto_splitter_settings.settings_map.is_empty() {
            return false;
        }

        self.state.module.reset();
        self.refresh_after_settings_edit();
        true
    }

    fn refresh_after_settings_edit(&mut self) {
        if self
            .sync_auto_splitter_settings_from_runtime()
            .structure_changed
        {
            self.refresh_auto_splitter_settings_panel();
        }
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
        let mut pending_change: Option<(String, AutoSplitterSettingValue)> = None;

        for binding in &self.state.auto_splitter_settings.bindings {
            match binding {
                AutoSplitterSettingBinding::Title { .. } => {}
                AutoSplitterSettingBinding::Bool {
                    key,
                    default_value,
                    handle,
                    ..
                } => {
                    let next_value = handle.get();

                    if let Some(value) = explicit_auto_splitter_bool_setting_change(
                        self.state.auto_splitter_settings.settings_map.get(key),
                        *default_value,
                        next_value,
                    ) {
                        pending_change = Some((key.clone(), value));
                        break;
                    }
                }

                AutoSplitterSettingBinding::Choice {
                    key,
                    default_option_key,
                    option_keys,
                    handle,
                    ..
                } => {
                    let Some(selected_index) = handle.selected_index() else {
                        continue;
                    };

                    let Some(selected_key) = option_keys.get(selected_index) else {
                        continue;
                    };

                    let current_key = self
                        .state
                        .auto_splitter_settings
                        .settings_map
                        .get(key)
                        .and_then(AutoSplitterSettingValue::as_string)
                        .map_or_else(|| default_option_key.clone(), ToString::to_string);

                    if *selected_key != current_key {
                        pending_change = Some((
                            key.clone(),
                            AutoSplitterSettingValue::String(selected_key.clone().into()),
                        ));
                        break;
                    }
                }

                AutoSplitterSettingBinding::TextInput {
                    key,
                    default_value,
                    handle,
                    ..
                } => {
                    // Empty strings and whitespace are meaningful text. Compare
                    // against the effective default without eagerly storing it.
                    if let Some(value) = explicit_auto_splitter_text_setting_change(
                        self.state.auto_splitter_settings.settings_map.get(key),
                        default_value,
                        handle.text(),
                    ) {
                        pending_change = Some((key.clone(), value));
                        break;
                    }
                }
                AutoSplitterSettingBinding::FileSelect { key, handle, .. } => {
                    let next_value = handle.text().trim().to_owned();
                    let current_value = auto_splitter_file_setting_display_value(
                        self.state.auto_splitter_settings.settings_map.get(key),
                    );

                    if next_value != current_value {
                        pending_change =
                            Some((key.clone(), auto_splitter_file_setting_value(&next_value)));
                        break;
                    }
                }
            }
        }

        let Some((key, value)) = pending_change else {
            return false;
        };

        self.apply_active_auto_splitter_setting_change(&key, value)
    }

    pub fn selected_auto_splitter_path(&self) -> Option<PathBuf> {
        let path = self.state.auto_splitter_path.text();
        let path = path.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    }

    /// The chooser for the file setting `key`, titled by the setting and
    /// starting at its current value, or None if there is no such setting.
    pub fn auto_splitter_setting_file_chooser(&self, key: &str) -> Option<FileChooser> {
        let AutoSplitterSettingBinding::FileSelect {
            description,
            filters,
            handle,
            ..
        } = self.file_setting(key)?
        else {
            return None;
        };

        let current_path = handle.text();
        let current_path = current_path.trim();
        Some(file_chooser_for_auto_splitter_filters(
            description,
            filters,
            (!current_path.is_empty()).then_some(Path::new(current_path)),
            self.state.language.get(),
        ))
    }

    /// Show the file the user chose in the setting `key`. Returns false if
    /// the setting is gone, as after the auto splitter changed meanwhile.
    pub fn select_auto_splitter_setting_file(&mut self, key: &str, path: &Path) -> bool {
        let Some(AutoSplitterSettingBinding::FileSelect { handle, .. }) = self.file_setting(key)
        else {
            return false;
        };

        sync_text_input(handle, &path.to_string_lossy());
        true
    }

    fn file_setting(&self, key: &str) -> Option<&AutoSplitterSettingBinding> {
        self.state.auto_splitter_settings.bindings.iter().find(|binding| {
            matches!(binding, AutoSplitterSettingBinding::FileSelect { key: binding_key, .. } if binding_key == key)
        })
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
