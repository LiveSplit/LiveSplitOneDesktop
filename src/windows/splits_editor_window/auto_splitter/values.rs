//! Owns existing pure settings-value conversions and explicit-edit decisions.
//! It does not access controls, runtimes or persistence. Callers distinguish text
//! from file paths: text keeps empty/whitespace overrides, file paths use the
//! existing trimming/WASI rules, and reset removes overrides rather than storing defaults.

use std::path::PathBuf;

use livesplit_core::auto_splitting::wasi_path;

use livesplit_core::auto_splitting::settings::{
    Map as AutoSplitterSettingsMap, Value as AutoSplitterSettingValue,
};

pub(super) fn auto_splitter_file_setting_display_value(
    value: Option<&AutoSplitterSettingValue>,
) -> String {
    let Some(value) = value.and_then(AutoSplitterSettingValue::as_string) else {
        return String::new();
    };

    wasi_path::to_native(value, true)
        .unwrap_or_else(|| PathBuf::from(value.as_ref()))
        .to_string_lossy()
        .into_owned()
}

pub(super) fn auto_splitter_file_setting_value(text: &str) -> AutoSplitterSettingValue {
    let text = text.trim();
    let path = PathBuf::from(text);
    let value = wasi_path::from_native(&path)
        .map_or_else(|| text.to_owned(), |path| path.to_owned().to_string());
    AutoSplitterSettingValue::String(value.into())
}

pub(super) fn explicit_auto_splitter_bool_setting_change(
    stored_value: Option<&AutoSplitterSettingValue>,
    default_value: bool,
    next_value: bool,
) -> Option<AutoSplitterSettingValue> {
    let current_value = stored_value
        .and_then(AutoSplitterSettingValue::to_bool)
        .unwrap_or(default_value);

    // Comparing against the effective value keeps an untouched control
    // implicit, while returning the exact next value records every real user
    // edit. In particular, toggling away from a default and then back returns
    // `Some(default_value)` instead of asking the caller to remove the entry.
    (next_value != current_value).then_some(AutoSplitterSettingValue::Bool(next_value))
}

pub(super) fn reset_auto_splitter_settings_map(
    current: &AutoSplitterSettingsMap,
) -> Option<AutoSplitterSettingsMap> {
    // Avoid publishing a new empty map when the component is already using
    // defaults. Besides making the disabled button a harmless no-op, this
    // prevents an unnecessary identity change that the polling path would
    // otherwise treat as a settings update.
    (!current.is_empty()).then(AutoSplitterSettingsMap::new)
}

pub(super) fn explicit_auto_splitter_text_setting_change(
    stored: Option<&AutoSplitterSettingValue>,
    default: &str,
    text: String,
) -> Option<AutoSplitterSettingValue> {
    let current = stored
        .and_then(AutoSplitterSettingValue::as_string)
        .map(AsRef::as_ref)
        .unwrap_or(default);
    (text != current).then(|| AutoSplitterSettingValue::String(text.into()))
}
