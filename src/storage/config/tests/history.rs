//! Exercise document selection, save destinations and remembered file history across reads and writes.

use crate::storage::{
    config::{
        tests::{layout_bytes, remembered, write_named_run},
        *,
    },
    documents::default_run,
    replacement::Overwrite,
};
use livesplit_core::{Layout, SharedTimer, run::LinkedLayout};
use std::{cell::Cell, slice};

fn known(config: &Config) -> Vec<(String, String, PathBuf)> {
    config
        .known_splits()
        .map(|(game, category, path)| (game.to_owned(), category.to_owned(), path.to_owned()))
        .collect()
}

#[track_caller]
fn save_named_run(config: &mut Config, timer: &SharedTimer, path: PathBuf) {
    document::SplitsSnapshot::capture(timer, |_| Some(document::AttemptTimes::Include))
        .unwrap()
        .save(path, |path, source| config.record_splits_save(path, source))
        .unwrap();
}

#[test]
fn saving_as_files_the_destination_only_under_the_names_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("known.lss");
    let other = directory.path().join("other.lss");
    write_named_run(&other, "fixture.other-game", "fixture.other-category");
    let saved = write_named_run(&path, "fixture.game", "fixture.category");
    // Writes are blocked, so nothing reaches the maintainer's configuration.
    let mut config = Config::session_defaults_for_test();
    let mut timer = Timer::new(saved).unwrap();
    config
        .open_splits(&mut timer, other.clone(), Lang::English)
        .unwrap();
    config
        .open_splits(&mut timer, path.clone(), Lang::English)
        .unwrap();

    // The editor renames the run, which is then saved over its own file.
    let mut edited = timer.run().clone();
    edited.set_game_name("fixture.renamed-game");
    edited.set_category_name("fixture.renamed-category");
    document::replace_run(&mut timer, edited, Lang::English).unwrap();
    let timer = timer.into_shared();
    save_named_run(&mut config, &timer, path.clone());

    let renamed = (
        "fixture.renamed-game".to_owned(),
        "fixture.renamed-category".to_owned(),
    );
    assert_eq!(
        known(&config),
        [
            (renamed.0.clone(), renamed.1.clone(), path.clone()),
            (
                "fixture.other-game".to_owned(),
                "fixture.other-category".to_owned(),
                other.clone()
            ),
        ]
    );

    // Saving over another known file replaces that file's entry too.
    save_named_run(&mut config, &timer, other.clone());
    assert_eq!(
        known(&config),
        [
            (renamed.0.clone(), renamed.1.clone(), path),
            (renamed.0, renamed.1, other),
        ]
    );
}

#[test]
fn saving_an_imported_run_as_a_native_file_keeps_both_files_in_history() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("imported.wsplit");
    let saved = directory.path().join("converted.lss");
    let bytes = b"Title=Original category\nFinish,0,10,10\n";
    fs::write(&source, bytes).unwrap();
    let lang = Lang::English;
    let mut config = Config::session_defaults_for_test();
    let mut timer = Timer::new(default_run(lang)).unwrap();
    config
        .open_splits(&mut timer, source.clone(), lang)
        .unwrap();

    // The imported file still contains its original category. Only the
    // native copy contains the edits made before Save As.
    let mut edited = timer.run().clone();
    edited.set_category_name("Edited category");
    timer.set_run(edited).unwrap();
    save_named_run(&mut config, &timer.into_shared(), saved.clone());

    assert_eq!(config.direct_splits_save_path().as_ref(), Some(&saved));
    assert_eq!(
        known(&config),
        [
            (String::new(), "Edited category".into(), saved),
            (String::new(), "Original category".into(), source.clone()),
        ]
    );
    assert_eq!(fs::read(source).unwrap(), bytes);
}

#[test]
fn startup_and_open_require_save_as_for_imported_splits() {
    let directory = tempfile::tempdir().unwrap();
    // The filename looks native. Only parsing the WSplit contents can tell
    // either entry point that Save would overwrite them in another format.
    let path = directory.path().join("imported.lss");
    let bytes = b"Title=fixture.category\nFinish,0,10,10\n";
    fs::write(&path, bytes).unwrap();
    let lang = Lang::English;
    let mut startup = Config::session_defaults_for_test();
    startup.splits.current = Some(SelectedFile::loaded(path.clone(), true));
    let run = startup.parse_run_or_default(lang);

    let mut opened = Config::session_defaults_for_test();
    let mut timer = Timer::new(default_run(lang)).unwrap();
    opened.open_splits(&mut timer, path.clone(), lang).unwrap();
    assert_eq!(run.category_name(), "fixture.category");
    assert_eq!(timer.run().category_name(), run.category_name());
    for config in [&startup, &opened] {
        assert_eq!(config.current_splits(), Some(path.as_path()));
        assert!(config.direct_splits_save_path().is_none());
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn reading_a_file_refiles_it_under_the_names_it_holds() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("known.lss");
    write_named_run(&path, "fixture.game", "fixture.category");
    let filed = vec![(
        "fixture.game".to_owned(),
        "fixture.category".to_owned(),
        path.clone(),
    )];

    // Both startup and an explicit open refresh labels from the file.
    let stale = || {
        let mut config = Config::session_defaults_for_test();
        config.splits.current = Some(remembered(path.clone()));
        config.splits.history.insert(
            path.clone(),
            SplitsEntry {
                game: "fixture.stale-game".into(),
                category: "fixture.stale-category".into(),
                ..SplitsEntry::default()
            },
        );
        config
    };
    let mut config = stale();
    let mut timer = Timer::new(default_run(Lang::English)).unwrap();
    config
        .open_splits(&mut timer, path.clone(), Lang::English)
        .unwrap();
    assert_eq!(known(&config), filed);

    let mut config = stale();
    let run = config.parse_run_or_default(Lang::English);
    assert_eq!(run.game_name(), "fixture.game");
    assert_eq!(known(&config), filed);
}

fn known_layouts(config: &Config) -> Vec<PathBuf> {
    config.known_layouts().map(Path::to_owned).collect()
}

#[test]
fn layouts_are_known_once_read_or_written() {
    let directory = tempfile::tempdir().unwrap();
    let [opened, linked, configured, saved] =
        ["opened", "linked", "configured", "saved"].map(|name| {
            let path = directory.path().join(format!("{name}.ls1l"));
            fs::write(
                &path,
                layout_bytes(&Layout::default_layout(Lang::English).settings()),
            )
            .unwrap();
            path
        });
    // Writes are blocked, so nothing reaches the maintainer's configuration.
    let mut config = Config::session_defaults_for_test();
    let mut timer = Timer::new(default_run(Lang::English)).unwrap();

    config.open_layout(Some(&mut timer), &opened).unwrap();
    assert_eq!(known_layouts(&config), slice::from_ref(&opened));
    assert_eq!(config.current_layout(), Some(opened.as_path()));

    // A new layout has no file; the known ones stay known.
    config.new_layout(Some(&mut timer), Lang::English);
    assert_eq!(known_layouts(&config), slice::from_ref(&opened));
    assert_eq!(config.current_layout(), None);

    let settings = Layout::default_layout(Lang::English).settings();
    document::Saved::write_layout(&saved, &settings, Overwrite::Allow).unwrap();
    config.record_layout_save(saved.clone(), WindowSize::default().logical_size());
    assert_eq!(known_layouts(&config), [opened.clone(), saved.clone()]);

    // At startup, the layout the timer loads is known too, whether the
    // splits link it or the configuration names it.
    let mut config = Config::session_defaults_for_test();
    config.layouts.current = Some(remembered(configured.clone()));
    let mut run = default_run(Lang::English);
    run.set_linked_layout(Some(LinkedLayout::Path(linked.to_str().unwrap().into())));
    config.parse_layout_or_default(&Timer::new(run).unwrap(), Lang::English);
    assert_eq!(known_layouts(&config), slice::from_ref(&linked));

    let mut config = Config::session_defaults_for_test();
    config.layouts.current = Some(remembered(configured.clone()));
    config.parse_layout_or_default(&timer, Lang::English);
    assert_eq!(known_layouts(&config), slice::from_ref(&configured));

    // A configured layout that cannot be read is not known.
    fs::remove_file(&configured).unwrap();
    let mut config = Config::session_defaults_for_test();
    config.layouts.current = Some(remembered(configured));
    config.parse_layout_or_default(&timer, Lang::English);
    assert!(known_layouts(&config).is_empty());
}

#[test]
fn restoring_a_linked_layout_writes_only_changes_to_selection_or_history() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("linked.ls1l");
    let lang = Lang::English;
    fs::write(
        &path,
        layout_bytes(&Layout::default_layout(lang).settings()),
    )
    .unwrap();
    let mut run = default_run(lang);
    run.set_linked_layout(Some(LinkedLayout::Path(path.to_str().unwrap().into())));
    let file = Timer::new(run).unwrap();
    let mut run = default_run(lang);
    run.set_linked_layout(Some(LinkedLayout::Default));
    let default = Timer::new(run).unwrap();

    let mut config = Config::session_defaults_for_test();
    // A successfully restored selection must also enter the history.
    config.layouts.current = Some(remembered(path.clone()));
    let writes = Rc::new(Cell::new(0));
    config.set_test_writer({
        let writes = writes.clone();
        move |_| writes.set(writes.get() + 1)
    });
    config.parse_layout_or_default(&file, lang);
    assert_eq!(known_layouts(&config), slice::from_ref(&path));
    assert_eq!(writes.get(), 1);

    // Restoring the session's file status must not rewrite identical preferences.
    config.layouts.current = Some(remembered(path.clone()));
    config.parse_layout_or_default(&file, lang);
    assert_eq!(config.direct_layout_save_path().as_ref(), Some(&path));
    assert_eq!(writes.get(), 1);

    config.parse_layout_or_default(&default, lang);
    assert!(config.current_layout().is_none());
    assert!(config.direct_layout_save_path().is_none());
    assert_eq!(writes.get(), 2);
    config.parse_layout_or_default(&default, lang);
    assert_eq!(writes.get(), 2);

    config.parse_layout_or_default(&file, lang);
    assert_eq!(config.current_layout(), Some(path.as_path()));
    assert_eq!(known_layouts(&config), slice::from_ref(&path));
    assert_eq!(writes.get(), 3);
}
