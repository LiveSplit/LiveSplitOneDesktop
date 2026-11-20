//! Exercise the build collector on disposable Git history and synthetic public
//! API records. These tests never consult a remote repository or modify HEAD.

#[path = "../../build/about/credits.rs"]
mod credits;
#[path = "../../build/about/history.rs"]
mod history;

use std::{path::Path, process::Command};
use tempfile::tempdir;

#[track_caller]
fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=.git/unused-hooks",
        ])
        .args(args)
        .env("GIT_AUTHOR_DATE", "2020-01-02T00:30:00+01:00")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[test]
fn temporary_branch_embeds_only_marked_history_and_tracks_the_checked_out_ref() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-b", "main"]);
    assert!(history::read(root).unwrap().head.is_none());
    git(root, &["commit", "--allow-empty", "-m", "Unlisted change"]);
    git(root, &["switch", "-c", "about-fixture"]);
    git(
        root,
        &[
            "commit",
            "--allow-empty",
            "-m",
            "Private subject",
            "-m",
            "Internal context.\n\nChangelog: First **paragraph**.\n\n- second paragraph\nChangelog (de): Erste Fassung\nChangelog(de): Zweite Fassung",
        ],
    );
    let marked = git(root, &["rev-parse", "HEAD"]);
    git(
        root,
        &["commit", "--allow-empty", "-m", "Another unlisted change"],
    );
    let data = history::read(root).unwrap();
    assert_eq!(data.head.unwrap(), git(root, &["rev-parse", "HEAD"]));
    assert!(
        data.inputs
            .iter()
            .any(|p| p.ends_with("refs/heads/about-fixture"))
    );
    assert_eq!(data.entries.len(), 1);
    let entry = &data.entries[0];
    assert_eq!(entry.commit, marked);
    assert_eq!(entry.timestamp, 1_577_921_400);
    assert_eq!(
        entry.messages,
        [
            (
                "en".into(),
                "First **paragraph**.\n\n- second paragraph".into()
            ),
            ("de".into(), "Zweite Fassung".into())
        ]
    );
    git(root, &["switch", "main"]);
    assert!(history::read(root).unwrap().entries.is_empty());
    let nested = tempfile::tempdir_in(root).unwrap();
    assert!(history::read(nested.path()).unwrap().head.is_none());
}

#[test]
fn latest_ten_marked_commits_keep_their_own_messages_in_reverse_order() {
    let dir = tempdir().unwrap();
    git(dir.path(), &["init", "-b", "fixture"]);
    for index in 0..12 {
        git(
            dir.path(),
            &[
                "commit",
                "--allow-empty",
                "-m",
                "Fixture",
                "-m",
                &format!("Changelog: Note {index}"),
            ],
        );
    }
    let history = history::read(dir.path()).unwrap();
    let notes: Vec<_> = history
        .entries
        .into_iter()
        .map(|entry| entry.messages)
        .collect();
    let expected: Vec<_> = (2..12)
        .rev()
        .map(|i| vec![("en".to_owned(), format!("Note {i}"))])
        .collect();
    assert_eq!(notes, expected);
}

#[test]
fn both_public_projects_count_towards_one_credit_per_human_account() {
    let users = [
        (1, "Alpha", 2, "User"),
        (2, "Beta", 3, "User"),
        (1, "Alpha", 2, "User"),
        (3, "Bot", 99, "Bot"),
        (4, "dependabot-preview", 99, "User"),
        (5, "Ada", 3, "User"),
    ];
    let ranked = credits::combine(
        users.map(|(id, name, contributions, kind)| credits::Account {
            id,
            login: name.into(),
            contributions,
            kind: kind.into(),
        }),
    );
    assert_eq!(
        ranked,
        [(1, "Alpha".into()), (5, "Ada".into()), (2, "Beta".into())]
    );
}
