//! Exercise recovery from rejected or unavailable documents at startup and on explicit open.

use crate::{
    layout::shared::SharedLayout,
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    storage::{
        config::{
            tests::{layout_bytes, remembered, write_named_run},
            *,
        },
        documents::{self as document, default_run},
    },
};
use livesplit_core::{
    Layout, layout,
    run::{LinkedLayout, saver::livesplit},
};
use std::assert_matches;

#[track_caller]
fn empty_layout_files(directory: &Path) -> [(PathBuf, Vec<u8>); 2] {
    let mut json = Vec::new();
    Layout::new().settings().write_json(&mut json).unwrap();
    let files = [
        (directory.join("empty.ls1l"), json),
        (
            directory.join("empty.lsl"),
            b"<Layout><Components></Components></Layout>".to_vec(),
        ),
    ];

    for (path, contents) in &files {
        fs::write(path, contents).unwrap();
    }

    files
}

#[track_caller]
fn assert_empty_layout_rejected(path: &Path) {
    let Err(error) = document::read_layout(path) else {
        panic!("a layout with no components must be rejected at the file boundary");
    };
    assert_matches!(
        error,
        document::OpenError::Layout(layout::parser::Error::Empty)
    );
}

#[test]
fn empty_layout_files_are_rejected_before_loading() {
    let directory = tempfile::tempdir().unwrap();

    for (path, original) in empty_layout_files(directory.path()) {
        assert_empty_layout_rejected(&path);
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn startup_empty_layouts_use_editable_defaults_and_keep_the_rejected_files() {
    let directory = tempfile::tempdir().unwrap();

    for (path, original) in empty_layout_files(directory.path()) {
        // A regression must fail before a mistakenly accepted linked path
        // could reach configuration persistence in the public load flow.
        assert_empty_layout_rejected(&path);

        for &lang in SUPPORTED_LANGUAGES {
            for linked in [false, true] {
                let mut config = Config::default();
                config.layouts.current =
                    (!linked).then(|| SelectedFile::loaded(path.clone(), true));
                let mut run = default_run(lang);

                if linked {
                    run.set_linked_layout(Some(LinkedLayout::Path(
                        path.to_str().unwrap().to_owned(),
                    )));
                }

                let timer = Timer::new(run).unwrap();
                let recovered = config.parse_layout_or_default(&timer, lang);
                let expected = layout_bytes(&Layout::default_layout(lang).settings());
                assert_eq!(layout_bytes(&recovered.settings()), expected);
                assert!(config.direct_layout_save_path().is_none());
                assert_eq!(
                    config.layouts.current.as_ref().map(|file| &file.path),
                    (!linked).then_some(&path)
                );

                // Exercise the same editor session/cancel storage as the UI,
                // without fonts, native windows or a GPU. The recovery must
                // satisfy its non-empty invariant and retain its snapshot.
                let shared = SharedLayout::new(recovered, config.main_window_size());
                let original_count = shared.settings().components.len();
                shared.open_editor();

                assert!(
                    shared
                        .try_with_editor_mut(|editor| editor.duplicate_component())
                        .is_some()
                );

                shared.mark_editor_modified();
                assert_eq!(shared.settings().components.len(), original_count + 1);
                shared.close_editor_and_discard();
                assert_eq!(layout_bytes(&shared.settings()), expected);
                assert!(!shared.is_modified());
            }
        }

        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn explicit_empty_layout_open_keeps_the_previous_paths_and_save_permission() {
    let directory = tempfile::tempdir().unwrap();
    let previous = directory.path().join("previous.ls1l");

    for (path, original) in empty_layout_files(directory.path()) {
        assert_empty_layout_rejected(&path);
        let mut config = Config::default();
        config.layouts.current = Some(SelectedFile::loaded(previous.clone(), true));
        let before = serde_json::to_string(&config).unwrap();
        let mut run = default_run(Lang::English);
        run.set_linked_layout(Some(LinkedLayout::Path(previous.to_str().unwrap().into())));
        let mut timer = Timer::new(run).unwrap();

        // Only successful opens publish a layout to the main window. Error
        // results must leave both its current path and the run's link alone.
        assert!(config.open_layout(Some(&mut timer), &path).is_err());
        assert_eq!(serde_json::to_string(&config).unwrap(), before);
        assert!(config.direct_layout_save_path().is_some());
        assert_matches!(
            timer.run().linked_layout(),
            Some(LinkedLayout::Path(path)) if Path::new(path) == previous
        );
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn empty_linked_layout_falls_back_to_a_valid_configured_layout_at_startup() {
    let directory = tempfile::tempdir().unwrap();
    let configured_path = directory.path().join("configured.ls1l");

    for (path, original) in empty_layout_files(directory.path()) {
        assert_empty_layout_rejected(&path);

        for &lang in SUPPORTED_LANGUAGES {
            let mut configured = Layout::default_layout(lang);
            // A distinct usable layout proves recovery chose the configured
            // file rather than silently replacing it with another default.
            configured.components.truncate(1);
            let contents = layout_bytes(&configured.settings());
            fs::write(&configured_path, &contents).unwrap();
            let mut config = Config::default();
            config.layouts.current = Some(remembered(configured_path.clone()));
            let mut run = default_run(lang);
            run.set_linked_layout(Some(LinkedLayout::Path(path.to_str().unwrap().into())));
            let timer = Timer::new(run).unwrap();
            let loaded = config.parse_layout_or_default(&timer, lang);
            assert_eq!(layout_bytes(&loaded.settings()), contents);
            assert!(config.direct_layout_save_path().is_some());
            assert_eq!(config.current_layout(), Some(configured_path.as_path()));
            assert_eq!(fs::read(&configured_path).unwrap(), contents);
        }

        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn explicit_empty_splits_open_keeps_the_previous_run_and_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("empty.lss");
    let previous = directory.path().join("previous.lss");
    let mut contents = String::new();
    livesplit::save_run(&Run::new(), &mut contents).unwrap();
    fs::write(&path, &contents).unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        let mut config = Config::default();
        config.splits.current = Some(SelectedFile::loaded(previous.clone(), true));
        let before = serde_json::to_string(&config).unwrap();
        let mut run = default_run(lang);
        run.set_game_name("fixture.previous-game");
        run.set_category_name("fixture.previous-category");
        run.segment_mut(0).set_name("fixture.previous-segment");
        let mut original_run = String::new();
        livesplit::save_run(&run, &mut original_run).unwrap();
        let mut timer = Timer::new(run).unwrap();
        let Err(error) = config.open_splits(&mut timer, path.clone(), lang) else {
            panic!("empty splits cannot replace the current run");
        };
        let mut retained_run = String::new();
        livesplit::save_run(timer.run(), &mut retained_run).unwrap();
        assert_matches!(
            error.downcast_ref::<document::OpenError>(),
            Some(document::OpenError::EmptyRun)
        );
        assert_eq!(retained_run, original_run);
        assert_eq!(serde_json::to_string(&config).unwrap(), before);
        assert!(config.direct_splits_save_path().is_some());
    }

    assert_eq!(fs::read_to_string(path).unwrap(), contents);
}

#[test]
fn startup_rejects_a_parsed_run_without_segments_before_constructing_the_timer() {
    use livesplit_core::run::saver;
    use std::fs;

    let mut xml = String::new();
    saver::livesplit::save_run(&Run::new(), &mut xml).unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), xml).unwrap();

    let mut config = Config::default();
    config.splits.current = Some(SelectedFile::loaded(file.path().to_owned(), true));
    let run = config.parse_run_or_default(Lang::English);
    assert!(!run.is_empty() && config.direct_splits_save_path().is_none());
    assert!(Timer::new(run).is_ok());
}

#[test]
fn startup_defaults_do_not_claim_unavailable_files_or_their_timer_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let splits = directory.path().join("known.lss");
    let layout = directory.path().join("known.ls1l");
    let prefs = directory.path().join("config.json");
    let lang = Lang::English;
    write_named_run(&splits, "Game", "Category");
    let layout_bytes = layout_bytes(&Layout::default_layout(lang).settings());
    fs::write(&layout, &layout_bytes).unwrap();
    let mut config = Config::default();
    let mut timer = Timer::new(default_run(lang)).unwrap();
    config
        .open_splits(&mut timer, splits.clone(), lang)
        .unwrap();
    config.open_layout(None, &layout).unwrap();
    let comparison = timer.run().comparisons().nth(1).unwrap().to_owned();
    assert!(config.set_comparison(comparison.clone()));
    assert!(config.set_timing_method(TimingMethod::GameTime));
    config.write_config(&prefs).unwrap();

    fs::remove_file(&splits).unwrap();
    fs::write(&layout, b"invalid layout").unwrap();
    let (mut config, warning) = Config::load_from_path(&prefs);
    assert!(warning.is_none());
    let mut fallback = Timer::new(config.parse_run_or_default(lang)).unwrap();
    let default_comparison = fallback.current_comparison().to_owned();
    config.configure_timer(&mut fallback);
    config.parse_layout_or_default(&fallback, lang);
    assert_eq!(fallback.current_timing_method(), TimingMethod::RealTime);
    assert_eq!(fallback.current_comparison(), default_comparison);
    assert!(config.current_splits_path().is_none());
    assert!(config.current_layout_path().is_none());
    assert!(!config.set_comparison(default_comparison));
    assert!(!config.set_timing_method(TimingMethod::RealTime));

    // Even an unrelated preference write must keep both retry paths and
    // the original file's settings. Repair the files before the next boot.
    config.set_main_window_size(LogicalSize::new(400.0, 500.0));
    config.write_config(&prefs).unwrap();
    write_named_run(&splits, "Recovered", "Category");
    fs::write(&layout, layout_bytes).unwrap();
    let (mut config, warning) = Config::load_from_path(&prefs);
    assert!(warning.is_none());
    let mut restored = Timer::new(config.parse_run_or_default(lang)).unwrap();
    config.configure_timer(&mut restored);
    config.parse_layout_or_default(&restored, lang);
    assert_eq!(restored.run().game_name(), "Recovered");
    assert_eq!(restored.current_comparison(), comparison);
    assert_eq!(restored.current_timing_method(), TimingMethod::GameTime);
    assert_eq!(config.direct_splits_save_path(), Some(splits));
    assert_eq!(config.direct_layout_save_path(), Some(layout));
}

#[test]
fn unavailable_startup_files_use_localized_defaults_without_overwrite_permission() {
    let directory = tempfile::tempdir().unwrap();
    let invalid = directory.path().join("invalid.data");
    let missing = directory.path().join("missing.data");
    let invalid_content = b"fixture.invalid.splits.and.layout";
    fs::write(&invalid, invalid_content).unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        for path in [&invalid, &missing] {
            let mut config = Config::default();
            config.splits.current = Some(SelectedFile::loaded(path.clone(), true));
            config.layouts.current = Some(SelectedFile::loaded(path.clone(), true));
            let run = config.parse_run_or_default(lang);
            assert_eq!(run.segment(0).name(), resolve(Label::Time, lang));
            let timer = Timer::new(run).unwrap();
            let layout = config.parse_layout_or_default(&timer, lang);
            let mut actual = Vec::new();
            layout.settings().write_json(&mut actual).unwrap();
            let mut expected = Vec::new();
            Layout::default_layout(lang)
                .settings()
                .write_json(&mut expected)
                .unwrap();
            assert_eq!(actual, expected);
            assert!(config.direct_splits_save_path().is_none());
            assert!(config.direct_layout_save_path().is_none());
        }
    }

    assert_eq!(fs::read(&invalid).unwrap(), invalid_content);
    assert!(!missing.exists());
}
