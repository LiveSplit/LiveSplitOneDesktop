//! Owns runtime-widget bindings and their existing in-place control refresh rules.
//! Layout and runtime publication stay outside this module. Callers match widgets
//! by key, replace bindings when the kind changes, and keep all handles on the UI
//! thread. New bindings receive resolved language for application placeholders;
//! module-authored descriptions and defaults are shown as authored.
//! Text styles capture the supplied appearance only for new bindings; in-place
//! synchronization retains existing models and their editing history.

use crate::ui::{
    editor_controls::sync_text_input,
    windows::editors::splits::auto_splitter::{
        AutoSplitterSettingTextChrome, auto_splitter_compact_text_input_handle,
        auto_splitter_setting_text_input_handle, values::auto_splitter_file_setting_display_value,
    },
};
use livesplit_core::{
    Lang,
    auto_splitting::settings::{
        FileFilter as AutoSplitterFileFilter, Map as AutoSplitterSettingsMap,
        Value as AutoSplitterSettingValue, Widget as AutoSplitterSettingsWidget,
        WidgetKind as AutoSplitterSettingsWidgetKind,
    },
};
use livesplit_gui::{
    theme::Appearance,
    widgets::{CollapsibleHandle, DropdownHandle, TextInputHandle, ToggleHandle},
};

pub enum AutoSplitterSettingBinding {
    Title {
        key: String,
        description: String,
        tooltip: Option<String>,
        heading_level: u32,
        handle: CollapsibleHandle,
    },
    Bool {
        key: String,
        description: String,
        tooltip: Option<String>,
        default_value: bool,
        handle: ToggleHandle,
    },
    Choice {
        key: String,
        description: String,
        tooltip: Option<String>,
        default_option_key: String,
        option_keys: Vec<String>,
        handle: DropdownHandle,
    },
    TextInput {
        key: String,
        description: String,
        tooltip: Option<String>,
        default_value: String,
        handle: TextInputHandle<AutoSplitterSettingTextChrome>,
    },
    FileSelect {
        key: String,
        description: String,
        tooltip: Option<String>,
        filters: Vec<AutoSplitterFileFilter>,
        handle: TextInputHandle<AutoSplitterSettingTextChrome>,
    },
}

impl AutoSplitterSettingBinding {
    // Descriptions, option names and tooltips are supplied by the module as
    // plain strings, with no locale variants in the runtime API. They are
    // module content, like a segment name: translating arbitrary text here
    // would be unreliable. All surrounding controls use our Label catalogue.
    pub fn from_widget(
        widget: &AutoSplitterSettingsWidget,
        settings_map: &AutoSplitterSettingsMap,
        lang: Lang,
        appearance: Appearance,
    ) -> Self {
        match &widget.kind {
            AutoSplitterSettingsWidgetKind::Title { heading_level } => Self::Title {
                key: widget.key.to_string(),
                description: widget.description.to_string(),
                tooltip: widget.tooltip.as_ref().map(ToString::to_string),
                heading_level: *heading_level,
                handle: CollapsibleHandle::new(true),
            },
            AutoSplitterSettingsWidgetKind::Bool { default_value } => Self::Bool {
                key: widget.key.to_string(),
                description: widget.description.to_string(),
                tooltip: widget.tooltip.as_ref().map(ToString::to_string),
                default_value: *default_value,
                handle: ToggleHandle::new(
                    settings_map
                        .get(&widget.key)
                        .and_then(AutoSplitterSettingValue::to_bool)
                        .unwrap_or(*default_value),
                ),
            },
            AutoSplitterSettingsWidgetKind::Choice {
                default_option_key,
                options,
            } => {
                let option_keys = options
                    .iter()
                    .map(|option| option.key.to_string())
                    .collect();
                let selected_key = settings_map
                    .get(&widget.key)
                    .and_then(AutoSplitterSettingValue::as_string)
                    .map_or_else(|| default_option_key.to_string(), ToString::to_string);
                let selected_index = options
                    .iter()
                    .position(|option| option.key.as_ref() == selected_key);

                Self::Choice {
                    key: widget.key.to_string(),
                    description: widget.description.to_string(),
                    tooltip: widget.tooltip.as_ref().map(ToString::to_string),
                    default_option_key: default_option_key.to_string(),
                    option_keys,
                    handle: DropdownHandle::new(
                        options.iter().map(|option| option.description.to_string()),
                        selected_index,
                    ),
                }
            }
            AutoSplitterSettingsWidgetKind::TextInput { default_value } => Self::TextInput {
                key: widget.key.to_string(),
                description: widget.description.to_string(),
                tooltip: widget.tooltip.as_ref().map(ToString::to_string),
                default_value: default_value.to_string(),
                handle: auto_splitter_compact_text_input_handle(
                    "",
                    settings_map
                        .get(&widget.key)
                        .and_then(AutoSplitterSettingValue::as_string)
                        .unwrap_or(default_value)
                        .to_string(),
                    appearance,
                ),
            },
            AutoSplitterSettingsWidgetKind::FileSelect { filters } => Self::FileSelect {
                key: widget.key.to_string(),
                description: widget.description.to_string(),
                tooltip: widget.tooltip.as_ref().map(ToString::to_string),
                filters: filters.as_ref().clone(),
                handle: auto_splitter_setting_text_input_handle(
                    auto_splitter_file_setting_display_value(settings_map.get(&widget.key)),
                    lang,
                    appearance,
                ),
            },
        }
    }

    pub fn key(&self) -> &str {
        match self {
            Self::Title { key, .. }
            | Self::Bool { key, .. }
            | Self::Choice { key, .. }
            | Self::TextInput { key, .. }
            | Self::FileSelect { key, .. } => key,
        }
    }

    pub fn sync_from_widget(
        &mut self,
        widget: &AutoSplitterSettingsWidget,
        settings_map: &AutoSplitterSettingsMap,
    ) -> Option<bool> {
        match (self, &widget.kind) {
            (
                Self::Title {
                    description,
                    tooltip,
                    heading_level,
                    ..
                },
                AutoSplitterSettingsWidgetKind::Title {
                    heading_level: next_heading_level,
                },
            ) => {
                let panel_changed = description.as_str() != widget.description.as_ref()
                    || tooltip.as_deref() != widget.tooltip.as_deref()
                    || *heading_level != *next_heading_level;
                *description = widget.description.to_string();
                *tooltip = widget.tooltip.as_ref().map(ToString::to_string);
                *heading_level = *next_heading_level;
                Some(panel_changed)
            }
            (
                Self::Bool {
                    description,
                    tooltip,
                    default_value,
                    handle,
                    ..
                },
                AutoSplitterSettingsWidgetKind::Bool {
                    default_value: next_default_value,
                },
            ) => {
                let panel_changed = description.as_str() != widget.description.as_ref()
                    || tooltip.as_deref() != widget.tooltip.as_deref();
                *description = widget.description.to_string();
                *tooltip = widget.tooltip.as_ref().map(ToString::to_string);
                *default_value = *next_default_value;

                handle.set(
                    settings_map
                        .get(&widget.key)
                        .and_then(AutoSplitterSettingValue::to_bool)
                        .unwrap_or(*next_default_value),
                );

                Some(panel_changed)
            }
            (
                Self::Choice {
                    description,
                    tooltip,
                    default_option_key,
                    option_keys,
                    handle,
                    ..
                },
                AutoSplitterSettingsWidgetKind::Choice {
                    default_option_key: next_default_option_key,
                    options,
                },
            ) => {
                let panel_changed = description.as_str() != widget.description.as_ref()
                    || tooltip.as_deref() != widget.tooltip.as_deref();
                let next_option_keys = options
                    .iter()
                    .map(|option| option.key.to_string())
                    .collect::<Vec<_>>();
                let next_selected_key = settings_map
                    .get(&widget.key)
                    .and_then(AutoSplitterSettingValue::as_string)
                    .map_or_else(|| next_default_option_key.to_string(), ToString::to_string);
                let next_selected_index = next_option_keys
                    .iter()
                    .position(|option_key| option_key == &next_selected_key);

                *description = widget.description.to_string();
                *tooltip = widget.tooltip.as_ref().map(ToString::to_string);
                *default_option_key = next_default_option_key.to_string();
                *option_keys = next_option_keys;
                // The returned panel-change flag already covers these option/selection changes.
                let _ =
                    handle.set_items(options.iter().map(|option| option.description.to_string()));
                let _ = handle.set_selected(next_selected_index);
                Some(panel_changed)
            }
            (
                Self::FileSelect {
                    description,
                    tooltip,
                    filters,
                    handle,
                    ..
                },
                AutoSplitterSettingsWidgetKind::FileSelect {
                    filters: next_filters,
                },
            ) => {
                let panel_changed = description.as_str() != widget.description.as_ref()
                    || tooltip.as_deref() != widget.tooltip.as_deref();
                *description = widget.description.to_string();
                *tooltip = widget.tooltip.as_ref().map(ToString::to_string);
                *filters = next_filters.as_ref().clone();

                sync_text_input(
                    handle,
                    &auto_splitter_file_setting_display_value(settings_map.get(&widget.key)),
                );

                Some(panel_changed)
            }
            (
                Self::TextInput {
                    description,
                    tooltip,
                    default_value,
                    handle,
                    ..
                },
                AutoSplitterSettingsWidgetKind::TextInput {
                    default_value: next_default,
                },
            ) => {
                let changed = description.as_str() != widget.description.as_ref()
                    || tooltip.as_deref() != widget.tooltip.as_deref();
                *description = widget.description.to_string();
                *tooltip = widget.tooltip.as_ref().map(ToString::to_string);
                *default_value = next_default.to_string();

                sync_text_input(
                    handle,
                    settings_map
                        .get(&widget.key)
                        .and_then(AutoSplitterSettingValue::as_string)
                        .unwrap_or(next_default),
                );

                Some(changed)
            }
            _ => None,
        }
    }
}
