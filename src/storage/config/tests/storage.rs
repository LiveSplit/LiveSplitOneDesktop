//! Exercise preference schema compatibility, write protection and retry behavior with temporary files.

use crate::{
    localization::{SUPPORTED_LANGUAGES, get_locale_opt, locale},
    storage::config::{tests::remembered, *},
};
use std::assert_matches;

#[test]
fn first_launch_uses_writable_defaults_without_creating_a_file_on_load() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let (config, warning) = Config::load_from_path(&path);

    assert!(warning.is_none());
    assert!(!path.exists());
    config.write_config(&path).unwrap();
    let (loaded, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());

    assert_eq!(
        serde_json::to_string(&loaded).unwrap(),
        serde_json::to_string(&config).unwrap()
    );
}

#[test]
fn version_one_fixture_survives_loading_and_saving() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let example = include_bytes!("../../../../tests/fixtures/config-v1.json");
    fs::write(&path, example).unwrap();

    let (config, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());
    assert_eq!(config.selected_theme(), ThemePreference::Dark);
    assert!(!config.hardware_acceleration());
    assert!(config.always_on_top());
    assert!(!config.ignore_mouse_while_running());
    assert_eq!(
        config.hotkeys().split,
        Some("Ctrl + Numpad1".parse().unwrap())
    );
    assert!(config.hotkeys().reset.is_none());
    config.write_config(&path).unwrap();

    // Compare values so formatting changes do not break the contract.
    let original: serde_json::Value = serde_json::from_slice(example).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved, original);
}

#[test]
fn version_one_round_trips_names_paths_and_per_file_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut config = Config::default();
    let run_path = PathBuf::from("runs/日本語/01.lss");
    let layout = PathBuf::from("layouts/large.ls1l");
    config.splits.current = Some(remembered(run_path.clone()));
    config.splits.history.insert(
        run_path.clone(),
        SplitsEntry {
            game: "null".into(),
            category: "<<".into(),
            timing_method: Some(TimingMethod::GameTime),
            comparison: Some("0xB".into()),
        },
    );
    config.layouts.set_layout(layout.clone(), true);
    config.write_config(&path).unwrap();

    let bytes = fs::read(&path).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["settings"]["theme"], "automatic");
    assert_eq!(json["settings"]["hardware_acceleration"], true);
    assert_eq!(json["integrations"]["speedrun_com"], true);
    assert_eq!(
        json["splits"]["history"][run_path.to_str().unwrap()],
        serde_json::json!({
            "game": "null", "category": "<<",
            "timing_method": "GameTime", "comparison": "0xB"
        })
    );

    let (loaded, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());
    assert_eq!(
        loaded.last_selected_path(document::Kind::Splits),
        Some(run_path)
    );
    assert_eq!(
        loaded.last_selected_path(document::Kind::Layout),
        Some(layout)
    );
    assert!(loaded.current_splits().is_none() && loaded.current_layout().is_none());
    assert_eq!(serde_json::to_value(&loaded).unwrap(), json);
}

#[test]
fn nonfinite_measurements_preserve_the_last_serializable_window_size() {
    let mut config = Config::default();
    let size = LogicalSize::new(340.5, 480.0);
    assert!(config.set_main_window_size(size));
    for invalid in [
        LogicalSize::new(f64::NAN, size.height),
        LogicalSize::new(size.width, f64::INFINITY),
    ] {
        assert!(!config.set_main_window_size(invalid));
    }
    let bytes = serde_json::to_vec(&config).unwrap();
    let loaded: Config = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(loaded.main_window_size(), size);
}

#[test]
fn unsupported_versions_and_incomplete_settings_are_protected_on_load() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let defaults = serde_json::to_value(Config::default()).unwrap();
    let mut future = defaults.clone();
    future["version"] = 2.into();
    let mut incomplete = defaults.clone();
    incomplete["settings"]
        .as_object_mut()
        .unwrap()
        .remove("hardware_acceleration");
    let mut unversioned = defaults;
    unversioned.as_object_mut().unwrap().remove("version");

    for invalid in [future, incomplete, unversioned] {
        let bytes = serde_json::to_vec(&invalid).unwrap();
        fs::write(&path, &bytes).unwrap();
        let (config, warning) = Config::load_from_path(&path);
        assert_eq!(warning.as_deref(), Some(path.as_path()));
        assert_matches!(
            config.write_config(&path),
            Err(WriteError::RecoveryRequired { .. })
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn long_histories_the_application_saved_load_again() {
    const PATHS: usize = 40_000;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut config = Config::default();
    for index in 0..PATHS {
        config.splits.history.insert(
            format!("/runs/{index}.lss").into(),
            SplitsEntry {
                game: "Game".into(),
                category: "Any%".into(),
                timing_method: Some(TimingMethod::RealTime),
                comparison: Some("Personal Best".into()),
            },
        );
    }

    config.write_config(&path).unwrap();
    let (reloaded, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());
    assert_eq!(reloaded.splits.history.len(), PATHS);
}

#[test]
fn valid_config_load_preserves_original_bytes_and_keeps_writes_enabled() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut config = Config::default();
    config.settings.theme = ThemePreference::Light;
    // Compact JSON is valid and visibly different from the pretty writer.
    let original = serde_json::to_vec(&config).unwrap();
    fs::write(&path, &original).unwrap();
    let (mut config, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());
    assert_eq!(config.selected_theme(), ThemePreference::Light);
    assert_eq!(fs::read(&path).unwrap(), original);
    config.settings.theme = ThemePreference::Dark;
    config.write_config(&path).unwrap();
    let (loaded, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());
    assert_eq!(loaded.selected_theme(), ThemePreference::Dark);
}

#[test]
fn malformed_config_uses_usable_defaults_and_blocks_every_write_until_restart() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");

    for original in [
        br#"{"settings": ["#.as_slice(),
        br#"{"version":"fixture.private-upload-key"}"#,
        b"\xff\xfe\x00",
    ] {
        fs::write(&path, original).unwrap();
        let (mut config, warning) = Config::load_from_path(&path);
        assert_eq!(warning.as_deref(), Some(path.as_path()));
        assert_eq!(fs::read(&path).unwrap(), original);

        for &lang in SUPPORTED_LANGUAGES {
            let run = config.parse_run_or_default(lang);
            let mut timer = Timer::new(run).unwrap();
            let layout = config.parse_layout_or_default(&timer, lang);
            assert!(!layout.components.is_empty());
            assert!(config.direct_splits_save_path().is_none());
            assert!(config.direct_layout_save_path().is_none());
            timer.start().unwrap();

            // The same final boundary serves automatic persistence and an
            // explicit Settings apply; defaults cannot authorize either.
            config.set_main_window_size(LogicalSize::new(600.0, 700.0));

            assert_matches!(
                config.write_config(&path),
                Err(WriteError::RecoveryRequired { .. })
            );

            let error = config
                .apply_settings_to_path(
                    SettingsPreferences {
                        hotkeys: HotkeyConfig::default(),
                        lang: Some(lang),
                        theme: ThemePreference::Light,
                        always_on_top: false,
                        save_on_reset: false,
                        ignore_mouse_while_running: false,
                        hardware_acceleration: false,
                        speedrun_com: false,
                        the_run: TheRunSettings::default(),
                    },
                    &path,
                )
                .unwrap_err();
            assert!(!error.to_string().contains("fixture.private-upload-key"));
            let WriteError::RecoveryRequired { path: refused } = error else {
                panic!("defaults must not replace a configuration that failed to load");
            };
            assert_eq!(refused, path);
            assert_eq!(config.selected_theme(), ThemePreference::Light);

            assert_eq!(
                get_locale_opt(config.selected_language()),
                Some(locale(lang))
            );

            assert_eq!(fs::read(&path).unwrap(), original);
        }

        // Moving the bad file is an explicit recovery action. This running
        // session still cannot replace it, but a new load enables saving.
        let backup = directory.path().join("config.json.backup");
        fs::rename(&path, &backup).unwrap();
        assert!(config.write_config(&path).is_err());
        assert!(!path.exists());
        let (restarted, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());
        restarted.write_config(&path).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), original);
        fs::remove_file(backup).unwrap();
    }
}

#[test]
fn unreadable_config_is_protected_even_if_repaired_during_the_session() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    // Reading a directory fails without OS-specific permission changes or
    // touching real preferences, including when tests run as an administrator.
    fs::create_dir(&path).unwrap();
    let (config, warning) = Config::load_from_path(&path);
    assert_eq!(warning.as_deref(), Some(path.as_path()));
    assert!(config.write_config(&path).is_err());
    assert!(path.is_dir());

    fs::remove_dir(&path).unwrap();
    let repaired =
        serde_json::to_vec(&Config::with_ui_preferences(None, ThemePreference::Light)).unwrap();
    fs::write(&path, &repaired).unwrap();
    assert!(config.write_config(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), repaired);

    let (restarted, warning) = Config::load_from_path(&path);
    assert!(warning.is_none());
    assert_eq!(restarted.selected_theme(), ThemePreference::Light);
    restarted.write_config(&path).unwrap();

    assert!(
        !fs::read_to_string(path)
            .unwrap()
            .contains("save_permission")
    );
}

#[test]
fn settings_write_failure_keeps_session_values_and_allows_a_real_retry() {
    fn settings(lang: Lang) -> SettingsPreferences {
        SettingsPreferences {
            hotkeys: HotkeyConfig {
                split: None,
                ..HotkeyConfig::default()
            },
            lang: Some(lang),
            theme: ThemePreference::Light,
            always_on_top: true,
            save_on_reset: true,
            ignore_mouse_while_running: true,
            hardware_acceleration: false,
            speedrun_com: false,
            the_run: TheRunSettings {
                upload_key: "fixture.private-upload-key".into(),
                live_tracking: false,
                stats_uploading: true,
            },
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");

    for &lang in SUPPORTED_LANGUAGES {
        // An existing directory at the file path forces an actual write
        // failure on every platform, without relying on ACLs or a user file.
        fs::create_dir(&path).unwrap();
        let mut config = Config::default();
        let error = config
            .apply_settings_to_path(settings(lang), &path)
            .unwrap_err();
        assert!(!error.to_string().contains("fixture.private-upload-key"));
        let WriteError::Io { path: failed, .. } = error else {
            panic!("a directory at the configuration path must fail to be written");
        };
        assert_eq!(failed, path);

        assert_eq!(
            get_locale_opt(config.selected_language()),
            Some(locale(lang))
        );

        assert_eq!(config.selected_theme(), ThemePreference::Light);
        assert!(config.always_on_top() && config.save_on_reset());
        assert!(config.ignore_mouse_while_running());
        assert!(!config.hardware_acceleration());
        assert!(!config.speedrun_com_enabled());
        assert!(config.hotkeys().split.is_none());
        assert!(config.the_run_settings() == settings(lang).the_run);

        // Repair the same destination and retry the same session values.
        fs::remove_dir(&path).unwrap();
        config
            .apply_settings_to_path(settings(lang), &path)
            .unwrap();
        let persisted: Config = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

        assert_eq!(
            get_locale_opt(persisted.selected_language()),
            Some(locale(lang))
        );

        assert_eq!(persisted.selected_theme(), ThemePreference::Light);
        assert!(persisted.always_on_top() && persisted.save_on_reset());
        assert!(persisted.ignore_mouse_while_running());
        assert!(!persisted.hardware_acceleration());
        assert!(!persisted.speedrun_com_enabled());
        assert!(persisted.hotkeys().split.is_none());
        assert!(persisted.the_run_settings() == settings(lang).the_run);
        fs::remove_file(&path).unwrap();
    }
}
