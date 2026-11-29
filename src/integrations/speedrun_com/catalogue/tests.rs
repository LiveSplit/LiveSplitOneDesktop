//! Exercises the same page-by-page work the editor drives, with isolated cache
//! files and a transport that only returns the offsets each test expects.

use super::*;
use std::{fs, future, time::UNIX_EPOCH};
use tempfile::TempDir;
use tokio::runtime::{Builder, Runtime};

impl Catalogue {
    pub fn partial_for_tests(games: Games) -> Self {
        let mut download = Download::new(None);
        download.append(games, 1);
        download.partial
    }
}

struct Harness {
    _directory: TempDir,
    path: PathBuf,
    runtime: Runtime,
}

impl Harness {
    fn cache_path(&self) -> impl FnOnce() -> Option<PathBuf> + use<> {
        let path = self.path.clone();
        move || Some(path)
    }

    #[track_caller]
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        Self {
            path: directory.path().join("cache").join("games.json.gz"),
            _directory: directory,
            runtime: Builder::new_current_thread().build().unwrap(),
        }
    }

    #[track_caller]
    fn disk(&self, work: Work) -> Update {
        self.runtime
            .block_on(work.run_with(
                self.cache_path(),
                |_| -> future::Ready<io::Result<(Games, Option<u64>)>> {
                    panic!("restoring cached pages must not start a request")
                },
            ))
            .unwrap()
    }

    #[track_caller]
    fn page(&self, work: Work, expected: u64, titles: &[&str], next: Option<u64>) -> Update {
        let mut actual = None;
        let games = titles
            .iter()
            .map(|name| (name.to_string(), name.to_string()))
            .collect();
        let update = self
            .runtime
            .block_on(work.run_with(self.cache_path(), |offset| {
                actual = Some(offset);
                future::ready(Ok((games, next)))
            }))
            .unwrap();
        assert_eq!(actual, Some(expected));
        update
    }

    #[track_caller]
    fn open(&self) -> Update {
        let mut update = self.disk(Work::Restore);
        if let Some(begin) = update.next.take() {
            let resumed = self.disk(begin);
            update.catalogue = resumed.catalogue.or(update.catalogue);
            update.next = resumed.next;
        }
        update
    }
}

#[test]
fn each_page_is_searchable_and_a_restart_requests_only_the_missing_suffix() {
    let fixture = Harness::new();
    let cold = fixture.open();
    assert!(cold.catalogue.is_none());
    let first = fixture.page(cold.next.unwrap(), 0, &["Sonic CD", "ゲーム"], Some(17));
    let first_index = first.catalogue.unwrap();
    assert_eq!(
        first_index.rank("Sonic", 1, &Ranking::default()).titles,
        ["Sonic CD"]
    );
    let second = fixture.page(first.next.unwrap(), 17, &["Sonic 2"], Some(39));
    assert_eq!(
        second.catalogue.unwrap().game_id("Sonic 2").unwrap(),
        "Sonic 2"
    );
    assert!(first_index.game_id("Sonic 2").is_none());
    // The JSON for the third page is complete, but power loss removed the
    // last byte of its gzip trailer. Only the first two pages may be adopted.
    let third = fixture.page(second.next.unwrap(), 39, &["Interrupted"], Some(52));
    drop(third.next);
    let checkpoint = fs::File::options()
        .write(true)
        .open(fixture.path.with_extension("partial.gz"))
        .unwrap();
    checkpoint
        .set_len(checkpoint.metadata().unwrap().len() - 1)
        .unwrap();
    drop(checkpoint);
    let resumed = fixture.open();
    let partial = resumed.catalogue.unwrap();
    assert!(partial.is_partial());
    assert!(partial.game_id("Interrupted").is_none());
    assert_eq!(
        partial.rank("ゲーム", 1, &Ranking::default()).titles,
        ["ゲーム"]
    );
    assert_eq!(
        partial.rank("Sonic 2", 1, &Ranking::default()).titles,
        ["Sonic 2"]
    );

    // A transport error leaves these same pages available on retry.
    let failed = fixture.runtime.block_on(resumed.next.unwrap().run_with(
        fixture.cache_path(),
        |offset| {
            assert_eq!(offset, 39);
            future::ready(Err(io::ErrorKind::TimedOut.into()))
        },
    ));
    assert!(failed.is_err());
    let retry = fixture.open();
    let last = fixture.page(retry.next.unwrap(), 39, &["Sonic Adventure"], None);
    assert!(last.next.is_none());
    let complete = last.catalogue.unwrap();
    assert!(!complete.is_partial());
    assert_eq!(
        complete.rank("Sonic 2", 1, &Ranking::default()).titles,
        partial.rank("Sonic 2", 1, &Ranking::default()).titles
    );
    let reopened = fixture.open();
    assert!(reopened.next.is_none());
    assert!(
        reopened
            .catalogue
            .unwrap()
            .game_id("Sonic Adventure")
            .is_some()
    );
}

#[test]
fn interrupted_refresh_keeps_all_of_the_previous_catalogue_searchable() {
    let fixture = Harness::new();
    fs::create_dir_all(fixture.path.parent().unwrap()).unwrap();
    Snapshot {
        fetched_at: UNIX_EPOCH,
        games: vec![("Old game".into(), "old".into())],
    }
    .save(&fixture.path)
    .unwrap();
    let stale = fixture.open();
    let current = stale.catalogue.unwrap();
    assert!(!current.is_partial());
    let first = fixture.page(stale.next.unwrap(), 0, &["New game"], Some(11));
    assert!(first.catalogue.is_none());
    drop(first.next);
    let resumed = fixture.open();
    assert!(resumed.catalogue.unwrap().game_id("Old game").is_some());
    let finished = fixture
        .page(resumed.next.unwrap(), 11, &["Another game"], None)
        .catalogue
        .unwrap();
    assert!(finished.game_id("Old game").is_none());
    assert!(finished.game_id("New game").is_some());
}

#[test]
fn corrupt_complete_cache_is_repaired_and_unwritable_cache_still_serves_games() {
    let mut fixture = Harness::new();
    fs::create_dir_all(fixture.path.parent().unwrap()).unwrap();
    fs::write(&fixture.path, b"incomplete").unwrap();
    let first = fixture.open();
    fixture.page(first.next.unwrap(), 0, &["First"], None);
    assert!(fixture.open().catalogue.unwrap().game_id("First").is_some());
    fixture.path = fixture.path.join("unwritable.json.gz");
    let first = fixture.open();
    let published = fixture.page(first.next.unwrap(), 0, &["Offline"], Some(3));
    assert!(published.catalogue.unwrap().game_id("Offline").is_some());
    let finished = fixture.page(published.next.unwrap(), 3, &["Other"], None);
    assert!(finished.catalogue.unwrap().game_id("Other").is_some());
}

#[test]
fn page_ranking_matches_a_complete_list_even_with_overlapping_pages() {
    let fixture = Harness::new();
    let mut next = fixture.open().next.unwrap();
    let mut last_partial = None;
    let mut incremental = Ranking::default();
    for (offset, titles) in [
        &["Sonic 2", "Other", "Sonic CD"][..],
        &["Sonic CD", "Sonic Advance"],
        &["Sonic Advance", "Sonic Adventure", "ゲーム"],
    ]
    .into_iter()
    .enumerate()
    {
        let update = fixture.page(next, offset as u64, titles, Some(offset as u64 + 1));
        last_partial = update.catalogue;
        let partial = last_partial.as_ref().unwrap();
        incremental = partial.rank("Sonic", 3, &incremental);
        assert_eq!(
            incremental.titles,
            partial.rank("Sonic", 3, &Ranking::default()).titles
        );
        assert_eq!(
            partial.rank("ゲーム", 1, &incremental).titles,
            partial.rank("ゲーム", 1, &Ranking::default()).titles
        );
        next = update.next.unwrap();
    }
    let partial = last_partial.unwrap();
    let full = fixture.page(next, 3, &[], None).catalogue.unwrap();
    assert_eq!(
        incremental.titles,
        full.rank("Sonic", 3, &incremental).titles
    );
    for query in ["Sonic", "Sonc adv", "ゲーム", "Other"] {
        for limit in [1, 3, 15] {
            assert_eq!(
                partial.rank(query, limit, &Ranking::default()).titles,
                full.rank(query, limit, &Ranking::default()).titles
            );
        }
    }
}

#[test]
fn an_old_checkpoint_resumes_and_the_finished_catalogue_can_then_refresh() {
    let fixture = Harness::new();
    let mut writer = Download::new(None);
    writer.started_at = UNIX_EPOCH;
    writer.restore(Some(fixture.path.clone()));
    let first = fixture.page(Work::Page(Box::new(writer)), 0, &["Saved"], Some(23));
    drop(first.next);

    let reopened = fixture.open();
    assert!(reopened.catalogue.unwrap().game_id("Saved").is_some());
    let finished = fixture
        .page(reopened.next.unwrap(), 23, &["Last"], None)
        .catalogue
        .unwrap();
    assert!(Work::needed(Some(&finished), UNIX_EPOCH).is_none());
    assert!(matches!(
        Work::needed(Some(&finished), UNIX_EPOCH + MAX_AGE),
        Some(Work::Begin { .. })
    ));
    let refreshing = fixture.open();
    assert!(refreshing.catalogue.unwrap().game_id("Last").is_some());
    assert!(refreshing.next.is_some());
}

#[test]
fn two_instances_cannot_publish_mixed_pages_or_overwrite_the_writers_checkpoint() {
    let fixture = Harness::new();
    let writer = fixture.page(fixture.open().next.unwrap(), 0, &["Writer"], Some(123));
    let other = fixture.open();
    let done = fixture.page(other.next.unwrap(), 0, &["Other"], None);
    assert!(done.catalogue.unwrap().game_id("Other").is_some());
    assert!(!fixture.path.exists());
    drop(writer.next);
    let restored = fixture.open();
    assert!(restored.catalogue.unwrap().game_id("Writer").is_some());
    let done = fixture.page(restored.next.unwrap(), 123, &["Last"], None);
    assert!(done.catalogue.unwrap().game_id("Other").is_none());
}
