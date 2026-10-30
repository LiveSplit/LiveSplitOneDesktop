//! File-boundary validation and continuation ownership without UI or preferences.
//! Fixtures use temporary documents; malformed files are never rewritten.

use crate::{config::default_run, document::*, localization::SUPPORTED_LANGUAGES};
use livesplit_core::run::saver::livesplit;

#[track_caller]
fn write_run(path: &Path, run: &Run) {
    let mut bytes = String::new();
    livesplit::save_run(run, &mut bytes).unwrap();
    fs::write(path, bytes).unwrap();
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
    let (loaded, loaded_path, native) = file.into_parts();
    assert_eq!(loaded.game_name(), "fixture.prepared-game");
    assert_eq!(loaded_path, path);
    assert!(native);
    assert_eq!(ready.remaining_files.len(), 1);
    assert!(alternative.take().is_none());
}
