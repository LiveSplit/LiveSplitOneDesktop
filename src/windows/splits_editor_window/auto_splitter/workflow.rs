//! Coordinates auto-splitter selection, settings
//! synchronization and persistence. Runtime implementation and control composition
//! remain elsewhere. Operations borrow only the feature and core editor on the UI
//! thread; path ownership, debounce,
//! cancellation, CAS publication and save ordering happen there too.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use livesplit_core::{
    Run, StoredAutoSplitterSettings, auto_splitting::settings::Value as AutoSplitterSettingValue,
};

use crate::{
    localization::Label,
    windows::splits_editor_window::{
        AUTO_SPLITTER_PATH_EDIT_DEBOUNCE, AUTO_SPLITTER_SETTINGS_POLL_INTERVAL,
        auto_splitter::{
            AutoSplitterEdit, AutoSplitterSettingBinding, AutoSplitterSettingsSyncResult,
            build_auto_splitter_settings_panel_content,
            file_dialogs::{
                auto_splitter_file_dialog_with_initial_path, file_dialog_for_auto_splitter_filters,
            },
            values::{
                auto_splitter_file_setting_display_value, auto_splitter_file_setting_value,
                explicit_auto_splitter_bool_setting_change,
                explicit_auto_splitter_text_setting_change, reset_auto_splitter_settings_map,
            },
        },
        util::sync_text_input,
    },
};

impl AutoSplitterEdit<'_> {
    pub(in crate::windows::splits_editor_window) fn choose_auto_splitter(&mut self) -> bool {
        let dialog = auto_splitter_file_dialog_with_initial_path(
            rfd::FileDialog::new()
                .set_title(self.resolve(Label::ChooseAutoSplitterTitle))
                .add_filter(self.resolve(Label::WebAssemblyModules), &["wasm"])
                .add_filter(self.resolve(Label::AllFiles), &["*"]),
            self.selected_auto_splitter_path().as_deref(),
        );
        let Some(path) = dialog.pick_file() else {
            return false;
        };

        let path = path.to_string_lossy().into_owned();
        sync_text_input(&self.state.auto_splitter_path, &path);
        true
    }

    pub(in crate::windows::splits_editor_window) fn sync_auto_splitter_selected_path(
        &mut self,
    ) -> bool {
        let selected_path = self.selected_auto_splitter_path();
        let changed = self.state.auto_splitter_settings.selected_path != selected_path;
        if !changed {
            return false;
        }

        if selected_path.is_none()
            && self
                .state
                .auto_splitter_settings
                .active_runtime_path
                .is_some()
        {
            let mut settings = StoredAutoSplitterSettings::new();
            settings.set_script_path(
                self.state
                    .auto_splitter_settings
                    .active_runtime_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned()),
            );
            settings.set_settings_map(self.state.auto_splitter_settings.settings_map.clone());
            self.state.catalog.inactive_settings = Some(settings);
        }
        self.state.auto_splitter_settings.selected_path = selected_path.clone();
        // Typing a new selection supersedes any in-flight download/compile.
        // Its private runtime remains gated even if blocking work finishes later.
        self.state.catalog.cancel();
        self.state
            .catalog
            .confirm_enabled
            .set(selected_path.is_none());

        // A settings surface is meaningful only for the module that produced
        // it. Remove the old controls as soon as the text changes rather than
        // displaying stale settings while a manually entered path is being
        // debounced or loaded by the application controller.
        self.state.auto_splitter_settings.clear();
        self.state.auto_splitter_path_edit_deadline = selected_path
            .is_some()
            .then(|| Instant::now() + AUTO_SPLITTER_PATH_EDIT_DEBOUNCE);
        changed
    }

    /// Deliver a manual path edit once its quiet period has elapsed. The only
    /// retained state is the real scheduling deadline, not an undelivered result:
    /// native picker/catalog selections cancel it and return their own command.
    pub(in crate::windows::splits_editor_window) fn auto_splitter_path_edit_command(
        &mut self,
        now: Instant,
    ) -> Option<crate::window_commands::SplitsEditorWindowCommand> {
        if self
            .state
            .auto_splitter_path_edit_deadline
            .is_none_or(|apply_at| now < apply_at)
        {
            return None;
        }

        self.state.auto_splitter_path_edit_deadline = None;
        Some(
            crate::window_commands::SplitsEditorWindowCommand::ApplyAutoSplitterSelection {
                auto_splitter_path: self.selected_auto_splitter_path(),
            },
        )
    }

    pub(in crate::windows::splits_editor_window) fn sync_auto_splitter_settings_from_runtime(
        &mut self,
    ) -> AutoSplitterSettingsSyncResult {
        let Some(settings_widgets) = self.state.active_auto_splitting_runtime.settings_widgets()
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
        let Some(settings_map) = self.state.active_auto_splitting_runtime.settings_map() else {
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

        let mut existing_bindings = std::mem::take(&mut self.state.auto_splitter_settings.bindings)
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

    pub(in crate::windows::splits_editor_window) fn apply_live_auto_splitter_selection(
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
        // Publish UI-owned selection changes independently of command-sink
        // blocking, including modules that never expose a settings widget.
        self.sync_stored_auto_splitter_settings_to_run();
        self.refresh_catalog(self.state.language.get());
        runtime_sync.changed()
    }

    pub(in crate::windows::splits_editor_window) fn refresh_auto_splitter_settings_panel(
        &mut self,
    ) {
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

    pub(in crate::windows::splits_editor_window) fn apply_active_auto_splitter_setting_change(
        &mut self,
        key: &str,
        value: AutoSplitterSettingValue,
    ) -> bool {
        // The runtime may change the settings map between reads, so update it
        // with the same compare-and-swap loop used by the reference tools.
        //
        // Presence in this map also records user intent. An absent entry means
        // the control has never been edited and should continue inheriting the
        // auto splitter's default. Once edited, the exact value must stay in
        // the map even when it happens to equal today's default, otherwise a
        // future default change would silently alter the user's saved choice.
        loop {
            let Some(old) = self.state.active_auto_splitting_runtime.settings_map() else {
                return false;
            };
            let mut new = old.clone();
            new.insert(key.to_owned().into(), value.clone());

            match self
                .state
                .active_auto_splitting_runtime
                .set_settings_map_if_unchanged(&old, new)
            {
                Some(true) => break,
                Some(false) => continue,
                None => return false,
            }
        }

        let runtime_sync = self.sync_auto_splitter_settings_from_runtime();
        if runtime_sync.structure_changed {
            self.refresh_auto_splitter_settings_panel();
        }
        self.sync_stored_auto_splitter_settings_to_run();
        true
    }

    pub(in crate::windows::splits_editor_window) fn reset_active_auto_splitter_settings(
        &mut self,
    ) -> bool {
        // Resetting is intentionally different from assigning each control's
        // current default value. An empty map records that every setting is
        // implicit, so a future version of the auto splitter can change its
        // defaults without old splits pinning today's values. Use the same
        // compare-and-swap loop as individual edits because the auto splitter
        // is allowed to update its settings map concurrently with the UI.
        loop {
            let Some(old) = self.state.active_auto_splitting_runtime.settings_map() else {
                return false;
            };
            let Some(defaults) = reset_auto_splitter_settings_map(&old) else {
                return false;
            };

            match self
                .state
                .active_auto_splitting_runtime
                .set_settings_map_if_unchanged(&old, defaults)
            {
                Some(true) => break,
                Some(false) => continue,
                None => return false,
            }
        }

        let runtime_sync = self.sync_auto_splitter_settings_from_runtime();
        if runtime_sync.structure_changed {
            self.refresh_auto_splitter_settings_panel();
        }
        self.sync_stored_auto_splitter_settings_to_run();
        true
    }

    pub(in crate::windows::splits_editor_window) fn stored_auto_splitter_settings_snapshot(
        &self,
    ) -> StoredAutoSplitterSettings {
        // The run's script path is the activation switch. Preserve the map when
        // disabling so reactivation can recover settings, but omit the path so
        // saving/reopening these splits cannot silently reactivate the module.
        if self.selected_auto_splitter_path().is_none()
            && let Some(settings) = &self.state.catalog.inactive_settings
        {
            let mut settings = settings.clone();
            settings.set_script_path(None::<String>);
            return settings;
        }
        let mut stored_settings = StoredAutoSplitterSettings::new();
        stored_settings.set_script_path(
            self.selected_auto_splitter_path()
                .map(|path| path.to_string_lossy().into_owned()),
        );

        // Only persist the live settings map when it belongs to the currently
        // selected auto splitter. The paths can differ briefly during manual
        // typing debounce; if Ok is pressed in that interval, the path is still
        // applied immediately but must start with defaults rather than settings
        // copied from the module that was just replaced.
        if self.state.auto_splitter_settings.selected_path
            == self.state.auto_splitter_settings.active_runtime_path
            && !self.state.auto_splitter_settings.settings_map.is_empty()
        {
            stored_settings
                .set_settings_map(self.state.auto_splitter_settings.settings_map.clone());
        }

        stored_settings
    }

    pub(in crate::windows::splits_editor_window) fn apply_auto_splitter_settings_to_run(
        &self,
        run: &mut Run,
    ) {
        run.set_stored_auto_splitter_settings(&self.stored_auto_splitter_settings_snapshot());
    }

    pub(in crate::windows::splits_editor_window) fn sync_stored_auto_splitter_settings_to_run(
        &self,
    ) {
        let mut timer = self
            .state
            .timer
            .write()
            .expect("timer lock should not be poisoned");
        // A preview for an edited game must not overwrite the original game's
        // saved settings. Ok copies this editor snapshot into the replacement
        // run; Cancel restores the original game's configured module.
        if timer.run().game_name() == self.editor.run().game_name() {
            timer.set_stored_auto_splitter_settings(&self.stored_auto_splitter_settings_snapshot());
        }
    }

    pub(in crate::windows::splits_editor_window) fn sync_auto_splitter_settings_from_controls(
        &mut self,
    ) -> bool {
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

    pub(in crate::windows::splits_editor_window) fn selected_auto_splitter_path(
        &self,
    ) -> Option<PathBuf> {
        let path = self.state.auto_splitter_path.text();
        let path = path.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    }

    pub(in crate::windows::splits_editor_window) fn choose_auto_splitter_setting_file(
        &mut self,
        key: &str,
    ) -> bool {
        let Some(AutoSplitterSettingBinding::FileSelect { filters, handle, .. }) = self.state.auto_splitter_settings
            .bindings
            .iter()
            .find(|binding| matches!(binding, AutoSplitterSettingBinding::FileSelect { key: binding_key, .. } if binding_key == key))
        else {
            return false;
        };

        let current_path = handle.text();
        let Some(path) = file_dialog_for_auto_splitter_filters(
            filters,
            (!current_path.trim().is_empty()).then_some(Path::new(current_path.trim())),
            self.state.language.get(),
        )
        .pick_file() else {
            return false;
        };

        sync_text_input(handle, &path.to_string_lossy());
        true
    }

    pub(in crate::windows::splits_editor_window) fn poll_auto_splitter_settings(
        &mut self,
        now: Instant,
        visible: bool,
    ) -> bool {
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
        if runtime_sync.changed() {
            self.sync_stored_auto_splitter_settings_to_run();
        }
        runtime_sync.changed()
    }
}
