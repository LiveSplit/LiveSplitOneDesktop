//! File-boundary validation and continuation ownership without UI or preferences.
//! Fixtures use temporary documents; malformed files are never rewritten.

use crate::{localization::SUPPORTED_LANGUAGES, storage::documents::*};
use livesplit_core::{Segment, TimeSpan, run::saver::livesplit};
use std::thread;

#[track_caller]
fn snapshot(timer: &SharedTimer) -> SplitsSnapshot<'_> {
    SplitsSnapshot::capture(timer, |_| Some(AttemptTimes::Include)).unwrap()
}

#[track_caller]
fn write_run(path: &Path, run: &Run) {
    let mut bytes = String::new();
    livesplit::save_run(run, &mut bytes).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn a_split_during_persistence_stays_unsaved_until_the_next_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("attempt.lss");
    let timer = Timer::new(default_run(Lang::English))
        .unwrap()
        .into_shared();
    timer.write().unwrap().start().unwrap();

    let first = snapshot(&timer)
        .persist_snapshot(|_, bytes| {
            // The writer has received its bytes but cannot finish until the command
            // returns. try_write makes a regression fail without hanging the suite.
            thread::scope(|scope| {
                scope
                    .spawn(|| timer.try_write().unwrap().split().unwrap())
                    .join()
                    .unwrap();
            });
            Saved::write(Kind::Splits, &path, bytes, Overwrite::Allow)
        })
        .unwrap();
    assert!(first.has_newer_splits());
    assert!(timer.read().unwrap().run().has_been_modified());
    let disk = RunFile::read(path.clone(), Lang::English)
        .unwrap()
        .into_parts()
        .0;
    assert!(
        disk.segment(0)
            .personal_best_split_time()
            .real_time
            .is_none()
    );

    let second = snapshot(&timer)
        .persist_snapshot(|_, bytes| Saved::write(Kind::Splits, &path, bytes, Overwrite::Allow))
        .unwrap();
    assert!(!second.has_newer_splits());
    assert!(!timer.read().unwrap().run().has_been_modified());
    let disk = RunFile::read(path, Lang::English).unwrap().into_parts().0;
    assert_eq!(
        disk.segment(0).personal_best_split_time(),
        timer.read().unwrap().run().segment(0).split_time()
    );
}

#[test]
fn skipping_a_split_during_a_write_is_detected_even_if_the_run_data_matches() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = default_run(Lang::English);
    run.push_segment(Segment::new("fixture.finish"));
    let timer = Timer::new(run).unwrap().into_shared();
    timer.write().unwrap().start().unwrap();
    let saved = snapshot(&timer)
        .persist_snapshot(|source, bytes| {
            let mut live = timer.try_write().unwrap();
            live.skip_split().unwrap();
            assert_eq!(source.run(), live.run());
            drop(live);
            Saved::write(
                Kind::Splits,
                &dir.path().join("skip.lss"),
                bytes,
                Overwrite::Allow,
            )
        })
        .unwrap();
    assert!(saved.has_newer_splits());
    assert!(timer.read().unwrap().run().has_been_modified());
}

#[test]
fn a_paused_attempt_can_be_saved_without_waiting_for_the_clock_to_stop() {
    let timer = Timer::new(default_run(Lang::English))
        .unwrap()
        .into_shared();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("paused.lss");
    timer.write().unwrap().start().unwrap();
    timer.write().unwrap().pause().unwrap();

    let saved = snapshot(&timer).save(path, |_, _| {}).unwrap();
    assert!(!saved.has_newer_splits());
    assert!(!timer.read().unwrap().run().has_been_modified());
}

#[test]
fn only_persistent_variable_updates_during_a_save_require_another_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("variables.lss");
    let mut run = default_run(Lang::English);
    run.metadata_mut()
        .custom_variable_mut("permanent")
        .permanent()
        .set_value("old");
    let timer = Timer::new(run).unwrap().into_shared();
    timer.write().unwrap().start().unwrap();

    for (name, changed) in [("temporary", false), ("permanent", true)] {
        let saved = snapshot(&timer)
            .persist_snapshot(|_, bytes| {
                let mut live = timer.try_write().unwrap();
                live.set_game_time(TimeSpan::from_seconds(2.0)).unwrap();
                live.set_custom_variable(name, "new");
                drop(live);
                Saved::write(Kind::Splits, &path, bytes, Overwrite::Allow)
            })
            .unwrap();
        assert_eq!(saved.has_newer_splits(), changed);
        assert_eq!(timer.read().unwrap().run().has_been_modified(), changed);
        let disk = RunFile::read(path.clone(), Lang::English)
            .unwrap()
            .into_parts()
            .0;
        assert_eq!(disk.metadata().custom_variable_value("temporary"), None);
        assert_eq!(
            disk.metadata().custom_variable_value("permanent"),
            Some("old")
        );
    }
}

#[test]
fn a_save_decision_compares_the_current_persistent_variable_values() {
    let mut run = default_run(Lang::English);
    let initial = AutoSplitterData::capture(&run);
    run.metadata_mut()
        .custom_variable_mut("route")
        .set_value("old");
    assert!(initial.matches(&run));
    run.metadata_mut().custom_variable_mut("route").permanent();
    assert!(!initial.matches(&run));

    let saved = AutoSplitterData::capture(&run);
    let variable = run.metadata_mut().custom_variable_mut("route");
    variable.set_value("new");
    assert!(!saved.matches(&run));
    run.metadata_mut()
        .custom_variable_mut("route")
        .set_value("old");
    assert!(saved.matches(&run));
}

#[test]
fn empty_runs_and_layouts_are_rejected_in_every_language() {
    let directory = tempfile::tempdir().unwrap();
    let splits = directory.path().join("empty.lss");
    let layout = directory.path().join("empty.LS1L");
    write_run(&splits, &Run::new());
    fs::write(&layout, r#"{"components":[]}"#).unwrap();
    let original = fs::read(&layout).unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        let Err(error) = Prepared::read(splits.clone(), lang) else {
            panic!("empty splits are invalid")
        };
        assert_eq!(error.to_string(), resolve(Label::EmptySplitsError, lang));
        assert!(Prepared::read(layout.clone(), lang).is_err());
    }

    assert_eq!(fs::read(layout).unwrap(), original);
}

#[test]
fn a_file_snapshot_is_owned_and_alternative_responses_deliver_it_only_once() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("imported.timer-format");
    let mut run = default_run(Lang::English);
    run.set_game_name("fixture.prepared-game");
    write_run(&path, &run);
    let document = Prepared::read(path.clone(), Lang::English).unwrap();
    assert_eq!(document.kind(), Kind::Splits);

    let request = OpenRequest::new(
        document,
        vec![directory.path().join("next.lss")].into_iter(),
    );

    let alternative = request.clone();
    fs::remove_file(&path).unwrap();
    let ready = request.take().unwrap();
    let Prepared::Splits(file) = ready.document else {
        panic!("the run keeps its document identity")
    };
    let (loaded, loaded_path, native, _) = file.into_parts();
    assert_eq!(loaded.game_name(), "fixture.prepared-game");
    assert_eq!(loaded_path, path);
    assert!(native);
    assert_eq!(ready.remaining_files.len(), 1);
    assert!(alternative.take().is_none());
}

#[test]
fn replacing_one_hard_link_keeps_the_other_entry_and_its_pending_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("current.lss");
    let alias = directory.path().join("alias.lss");
    let mut run = default_run(Lang::English);
    run.set_game_name("fixture.original");
    write_run(&path, &run);
    fs::hard_link(&path, &alias).unwrap();
    let request = OpenRequest::new(
        Prepared::read(alias.clone(), Lang::English).unwrap(),
        Vec::new().into_iter(),
    );
    run.set_game_name("fixture.saved");
    let mut bytes = String::new();
    livesplit::save_run(&run, &mut bytes).unwrap();
    let saved = Saved::write(Kind::Splits, &path, bytes.into_bytes(), Overwrite::Allow).unwrap();
    run.set_game_name("fixture.external-writer");
    write_run(&path, &run);
    request.refresh_saved(&saved, Lang::English).unwrap();
    let Prepared::Splits(file) = request.take().unwrap().document else {
        panic!("splits remain splits");
    };
    assert_eq!(file.into_parts().0.game_name(), "fixture.original");
    assert_eq!(
        RunFile::read(alias, Lang::English)
            .unwrap()
            .into_parts()
            .0
            .game_name(),
        "fixture.original"
    );
}

#[test]
fn saved_layouts_refresh_from_the_write_and_other_files_keep_their_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("current.ls1l");
    let other = directory.path().join("other.ls1l");
    let mut original = Vec::new();
    Layout::default_layout(Lang::English)
        .settings()
        .write_json(&mut original)
        .unwrap();
    fs::write(&path, &original).unwrap();
    fs::write(&other, &original).unwrap();
    let request = OpenRequest::new(
        Prepared::read(path.clone(), Lang::English).unwrap(),
        Vec::new().into_iter(),
    );
    let unrelated = OpenRequest::new(
        Prepared::read(other, Lang::English).unwrap(),
        Vec::new().into_iter(),
    );
    let mut settings = Layout::default_layout(Lang::English).settings();
    settings.components.truncate(1);
    let mut bytes = Vec::new();
    settings.write_json(&mut bytes).unwrap();
    let saved = Saved::write(Kind::Layout, &path, bytes, Overwrite::Allow).unwrap();
    fs::write(path, b"external invalid contents").unwrap();
    request.refresh_saved(&saved, Lang::English).unwrap();
    unrelated.refresh_saved(&saved, Lang::English).unwrap();
    let Prepared::Layout(file) = request.take().unwrap().document else {
        panic!("layout remains layout");
    };
    assert_eq!(file.into_parts().0.settings().components.len(), 1);
    let Prepared::Layout(file) = unrelated.take().unwrap().document else {
        panic!("layout remains layout");
    };
    assert_eq!(
        file.into_parts().0.settings().components.len(),
        Layout::default_layout(Lang::English)
            .settings()
            .components
            .len()
    );
}

#[test]
fn splits_saved_over_a_pending_layout_invalidate_only_the_replaced_entry() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("pending.ls1l");
    let alias = directory.path().join("alias.ls1l");
    let lang = Lang::English;
    Saved::write_layout(
        &path,
        &Layout::default_layout(lang).settings(),
        Overwrite::Allow,
    )
    .unwrap();
    fs::hard_link(&path, &alias).unwrap();
    let pending = |path| {
        Prepared::read(path, lang)
            .map(|document| OpenRequest::new(document, Vec::new().into_iter()))
    };
    let replaced = pending(path.clone()).unwrap();
    let retained = pending(alias).unwrap();
    let timer = Timer::new(default_run(lang)).unwrap().into_shared();
    let saved = snapshot(&timer).save(path, |_, _| {}).unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        assert_eq!(
            replaced
                .refresh_saved(&saved, lang)
                .unwrap_err()
                .to_string(),
            resolve(Label::FileSavedAsDifferentType, lang)
        );
    }
    retained.refresh_saved(&saved, lang).unwrap();
    assert_eq!(retained.take().unwrap().document.kind(), Kind::Layout);
}

#[test]
fn saving_splits_with_a_changed_layout_link_updates_the_pending_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("current.lss");
    let mut run = default_run(Lang::English);
    write_run(&path, &run);
    let request = OpenRequest::new(
        Prepared::read(path.clone(), Lang::English).unwrap(),
        Vec::new().into_iter(),
    );
    assert!(!request.replaces_linked_layout());

    for link in [Some(LinkedLayout::Default), None] {
        let replaces = link.is_some();
        run.set_linked_layout(link);
        let mut bytes = String::new();
        livesplit::save_run(&run, &mut bytes).unwrap();
        let saved =
            Saved::write(Kind::Splits, &path, bytes.into_bytes(), Overwrite::Allow).unwrap();
        request.refresh_saved(&saved, Lang::English).unwrap();
        assert_eq!(request.replaces_linked_layout(), replaces);
    }
}

#[cfg(unix)]
#[test]
fn a_dangling_link_occupies_an_imports_suggested_save_name() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("timer.lsl");
    let target = directory.path().join("absent");
    symlink(&target, source.with_extension("ls1l")).unwrap();

    assert_eq!(
        Kind::Layout.import_save_location(&source).as_deref(),
        Some(directory.path())
    );
    assert!(!target.exists());
}

#[cfg(unix)]
#[test]
fn opening_a_symlink_and_saving_its_target_uses_the_exact_saved_bytes() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("run.lss");
    let alias = dir.path().join("alias.lss");
    let mut run = default_run(Lang::English);
    write_run(&target, &run);
    symlink("run.lss", &alias).unwrap();
    let request = OpenRequest::new(
        Prepared::read(alias, Lang::English).unwrap(),
        Vec::new().into_iter(),
    );
    run.set_game_name("fixture.saved");
    let mut xml = String::new();
    livesplit::save_run(&run, &mut xml).unwrap();
    let saved = Saved::write(Kind::Splits, &target, xml.into_bytes(), Overwrite::Allow).unwrap();
    // Changing the directory entry after the save cannot substitute a
    // different version for what the runner just agreed to keep.
    fs::remove_file(&target).unwrap();
    run.set_game_name("fixture.external");
    write_run(&target, &run);
    request.refresh_saved(&saved, Lang::English).unwrap();
    let Prepared::Splits(file) = request.take().unwrap().document else {
        panic!("expected splits");
    };
    assert_eq!(file.into_parts().0.game_name(), "fixture.saved");
}
