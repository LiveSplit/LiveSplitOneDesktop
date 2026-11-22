//! Synchronizes module-provided widgets with one owner's draft. Callers route
//! settings buttons and decide when changes are published to the running timer.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::{EditorControls, sync_text_input},
        windows::editors::splits::{
            auto_splitter::{
                AutoSplitterSettingBinding, AutoSplitterSettingsEditor,
                AutoSplitterSettingsSyncResult, ModuleDraft,
                build_auto_splitter_settings_panel_content,
                file_dialogs::file_chooser_for_auto_splitter_filters,
                panel::SettingsButtons,
                values::{
                    auto_splitter_file_setting_display_value, auto_splitter_file_setting_value,
                    explicit_auto_splitter_bool_setting_change,
                    explicit_auto_splitter_text_setting_change,
                },
            },
            style::{auto_splitter_path_input_style, auto_splitter_setting_section_style},
        },
    },
};
use livesplit_core::{Lang, auto_splitting::settings::Value as AutoSplitterSettingValue};
use livesplit_gui::{file_chooser::FileChooser, theme::Appearance};
use std::{collections::HashMap, mem, path::Path, sync::Arc};

impl<A: SettingsButtons> AutoSplitterSettingsEditor<A> {
    pub fn refresh_panel(
        &self,
        language: &LanguageHandle,
        appearance: Appearance,
        controls: &EditorControls,
    ) {
        self.settings_panel
            .set_child(build_auto_splitter_settings_panel_content(
                self,
                language.clone(),
                appearance,
                controls,
                &auto_splitter_setting_section_style(appearance),
            ));
    }

    pub fn refresh_chrome(&self, language: Lang, appearance: Appearance) {
        for binding in &self.bindings {
            match binding {
                AutoSplitterSettingBinding::TextInput { handle, .. } => {
                    handle.with_field_mut(|field| {
                        field.data.style = auto_splitter_path_input_style(appearance)
                    })
                }
                AutoSplitterSettingBinding::FileSelect { handle, .. } => {
                    handle.with_field_mut(|field| {
                        field.data.style = auto_splitter_path_input_style(appearance);
                        field.data.placeholder =
                            resolve(Label::AutoSplitterDefaultPlaceholder, language).to_owned();
                    })
                }
                _ => {}
            }
        }
    }

    pub fn sync(
        &mut self,
        module: &mut ModuleDraft,
        language: Lang,
        appearance: Appearance,
    ) -> AutoSplitterSettingsSyncResult {
        let widgets = module.widgets();
        let Some((settings_widgets, settings_map)) = widgets.zip(module.settings()) else {
            let structure_changed = !self.settings_widgets.is_empty()
                || !self.settings_map.is_empty()
                || !self.bindings.is_empty();
            self.clear();

            return AutoSplitterSettingsSyncResult {
                structure_changed,
                values_changed: structure_changed,
            };
        };

        let widgets_changed = !Arc::ptr_eq(&self.settings_widgets, &settings_widgets);

        let map_changed = !self.settings_map.is_unchanged(&settings_map);
        self.reset_enabled.set(!settings_map.is_empty());

        if !widgets_changed && !map_changed {
            return AutoSplitterSettingsSyncResult::default();
        }

        let previous_binding_order = self
            .bindings
            .iter()
            .map(|binding| binding.key().to_owned())
            .collect::<Vec<_>>();

        let mut structure_changed = previous_binding_order.len() != settings_widgets.len()
            || previous_binding_order
                .iter()
                .map(String::as_str)
                .ne(settings_widgets.iter().map(|widget| widget.key.as_ref()));

        let mut existing_bindings = mem::take(&mut self.bindings)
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
                            language,
                            appearance,
                        ));
                    }
                }
            } else {
                structure_changed = true;
                next_bindings.push(AutoSplitterSettingBinding::from_widget(
                    widget,
                    &settings_map,
                    language,
                    appearance,
                ));
            }
        }

        if !existing_bindings.is_empty() {
            structure_changed = true;
        }

        self.settings_widgets = settings_widgets.clone();
        self.settings_map = settings_map.clone();
        self.bindings = next_bindings;

        AutoSplitterSettingsSyncResult {
            structure_changed,
            values_changed: map_changed || widgets_changed,
        }
    }

    pub fn pending_change(&self) -> Option<(String, AutoSplitterSettingValue)> {
        let mut pending_change: Option<(String, AutoSplitterSettingValue)> = None;

        for binding in &self.bindings {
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
                        self.settings_map.get(key),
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
                        self.settings_map.get(key),
                        default_value,
                        handle.text(),
                    ) {
                        pending_change = Some((key.clone(), value));
                        break;
                    }
                }
                AutoSplitterSettingBinding::FileSelect { key, handle, .. } => {
                    let next_value = handle.text().trim().to_owned();
                    let current_value =
                        auto_splitter_file_setting_display_value(self.settings_map.get(key));

                    if next_value != current_value {
                        pending_change =
                            Some((key.clone(), auto_splitter_file_setting_value(&next_value)));
                        break;
                    }
                }
            }
        }

        pending_change
    }

    /// The chooser for the file setting `key`, titled by the setting and
    /// starting at its current value, or None if there is no such setting.
    pub fn auto_splitter_setting_file_chooser(
        &self,
        key: &str,
        language: Lang,
    ) -> Option<FileChooser> {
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
            language,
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
        self.bindings.iter().find(|binding| {
            matches!(binding, AutoSplitterSettingBinding::FileSelect { key: binding_key, .. } if binding_key == key)
        })
    }
}
