//! Owns the existing filter-localization and explicit-default/reset regressions.
//! It performs no native dialog or runtime activation. Fixtures exercise pure helper
//! behavior and serialization; the module path and assertions are shared.

mod presentation;

use crate::{
    localization::{Label, LanguageHandle, resolve},
    timer::auto_splitter::boolean,
    ui::auto_splitter_form::{
        file_dialogs::{
            auto_splitter_filter_extensions, auto_splitter_mime_description,
            auto_splitter_name_filter_description,
        },
        panel::{SectionCommand, SettingsButtons},
    },
};
use livesplit_core::{
    Lang, StoredAutoSplitterSettings,
    auto_splitting::settings::{
        FileFilter as AutoSplitterFileFilter, Map as AutoSplitterSettingsMap,
        Value as AutoSplitterSettingValue,
    },
};
use std::{assert_matches, path::PathBuf};

/// A windowless consumer can inspect menu destinations as well as painted labels.
#[derive(Clone)]
pub enum FormAction {
    Label(&'static str),
    Section(SectionCommand, &'static str),
}

impl livesplit_gui::widgets::ButtonData for FormAction {
    fn label(&self) -> &str {
        match self {
            Self::Label(label) | Self::Section(_, label) => label,
        }
    }
}

impl SettingsButtons for FormAction {
    fn reset(language: &LanguageHandle) -> Self {
        Self::Label(resolve(Label::ResetToDefaults, language.get()))
    }

    fn choose_file(_: String, language: &LanguageHandle) -> Self {
        Self::Label(resolve(Label::Open, language.get()))
    }

    fn drop_file(key: String, _: PathBuf, language: &LanguageHandle) -> Self {
        Self::choose_file(key, language)
    }

    fn set_section(command: SectionCommand, language: &LanguageHandle) -> Self {
        let label = resolve(command.label(), language.get());
        Self::Section(command, label)
    }
}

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
    assert!(boolean::change(settings_map.get("start_automatically"), false, false,).is_none());

    assert!(settings_map.is_empty());
}

#[test]
fn toggle_changed_away_and_back_persists_explicit_default() {
    let key = "start_automatically";
    let default_value = false;
    let mut settings_map = AutoSplitterSettingsMap::new();

    let changed_away = boolean::change(settings_map.get(key), default_value, true)
        .expect("toggling away from the default should be an explicit edit");
    settings_map.insert(key.into(), changed_away);

    let changed_back = boolean::change(settings_map.get(key), default_value, false)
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
