//! Owns the existing filter-localization and explicit-default/reset regressions.
//! It performs no native dialog or runtime activation. Fixtures exercise pure helper
//! behavior and serialization; the module path and assertions are shared.

use crate::windows::splits_editor_window::auto_splitter::{
    file_dialogs::{
        auto_splitter_filter_extensions, auto_splitter_mime_description,
        auto_splitter_name_filter_description,
    },
    values::{explicit_auto_splitter_bool_setting_change, reset_auto_splitter_settings_map},
};
use livesplit_core::{
    Lang, StoredAutoSplitterSettings,
    auto_splitting::settings::{
        FileFilter as AutoSplitterFileFilter, Map as AutoSplitterSettingsMap,
        Value as AutoSplitterSettingValue,
    },
};
use std::assert_matches;

#[test]
fn file_filter_descriptions_use_the_requested_language() {
    assert_eq!(
        auto_splitter_name_filter_description("*.abcxyz *.defxyz", Lang::German),
        "ABCXYZ, DEFXYZ-Dateien"
    );

    assert_eq!(
        auto_splitter_mime_description("audio", "*", Lang::German),
        "Audiodateien"
    );

    assert_eq!(
        auto_splitter_mime_description("image", "png", Lang::Japanese),
        "画像 (image/png)"
    );

    assert_eq!(
        auto_splitter_mime_description("application", "json", Lang::French),
        "Fichiers (application/json)"
    );
}

#[test]
fn module_authored_file_filter_descriptions_are_preserved() {
    let filter = AutoSplitterFileFilter::Name {
        description: Some("Game-specific files".into()),
        pattern: "*.abcxyz".into(),
    };

    let (label, extensions) = auto_splitter_filter_extensions(&filter, Lang::English).unwrap();
    assert_eq!(label, "Game-specific files");
    assert_eq!(extensions, ["abcxyz"]);
}

#[test]
fn untouched_toggle_default_stays_implicit() {
    let settings_map = AutoSplitterSettingsMap::new();

    // Merely displaying the default must not materialize a stored value:
    // absence is what lets a never-edited field follow future defaults.
    assert!(
        explicit_auto_splitter_bool_setting_change(
            settings_map.get("start_automatically"),
            false,
            false,
        )
        .is_none()
    );

    assert!(settings_map.is_empty());
}

#[test]
fn toggle_changed_away_and_back_persists_explicit_default() {
    let key = "start_automatically";
    let default_value = false;
    let mut settings_map = AutoSplitterSettingsMap::new();

    let changed_away =
        explicit_auto_splitter_bool_setting_change(settings_map.get(key), default_value, true)
            .expect("toggling away from the default should be an explicit edit");
    settings_map.insert(key.into(), changed_away);

    let changed_back =
        explicit_auto_splitter_bool_setting_change(settings_map.get(key), default_value, false)
            .expect("toggling back to the default should remain an explicit edit");
    settings_map.insert(key.into(), changed_back);

    assert_matches!(
        settings_map.get(key),
        Some(AutoSplitterSettingValue::Bool(false))
    );

    // Exercise the same XML boundary used by the splits saver. The explicit
    // default must survive serialization rather than disappearing as an
    // optimization.
    let mut stored = StoredAutoSplitterSettings::new();
    stored.set_settings_map(settings_map);
    let reparsed = StoredAutoSplitterSettings::parse(&stored.to_xml_string()).unwrap();
    assert_matches!(
        reparsed.settings_map().get(key),
        Some(AutoSplitterSettingValue::Bool(false))
    );
}

#[test]
fn reset_removes_all_explicit_values_including_explicit_defaults() {
    let mut settings_map = AutoSplitterSettingsMap::new();

    settings_map.insert(
        "start_automatically".into(),
        AutoSplitterSettingValue::Bool(false),
    );

    settings_map.insert(
        "route".into(),
        AutoSplitterSettingValue::String("standard".into()),
    );

    let reset = reset_auto_splitter_settings_map(&settings_map)
        .expect("a map with overrides should be resettable");
    assert!(reset.is_empty());
    let mut stored = StoredAutoSplitterSettings::new();
    stored.set_settings_map(reset.clone());
    assert!(stored.settings_map().is_empty());

    // Once reset, there is no further state change to publish.
    assert!(reset_auto_splitter_settings_map(&reset).is_none());
}
