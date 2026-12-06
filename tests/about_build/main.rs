//! Exercise the build collector on disposable Git history and synthetic public
//! API records. These tests never consult a remote repository or modify HEAD.
//!
//! A test run from a Git hook or `git rebase --exec` inherits the variables
//! through which that process selects its repository. Fixture commands clear
//! them using the installed Git's own list, independently of the collector's
//! `git_command`, so a regression in the collector can fail these tests but
//! cannot make a fixture write to the invoking repository. The collector is
//! exposed to an injected repository only inside a child process, where that
//! repository is a disposable decoy.

#[path = "../../build/about/credits.rs"]
mod credits;
#[path = "../../build/about/history.rs"]
mod history;

use std::{env, fs, path::Path, process::Command};
use tempfile::tempdir;

/// The test that the isolation test runs in a child process with a decoy
/// `GIT_DIR`. It reads history from an unborn, a committed and a switched
/// branch, which covers every Git command the collector runs.
const ISOLATED_TEST: &str =
    "temporary_branch_embeds_only_marked_history_and_tracks_the_checked_out_ref";

/// Variables carrying command-scoped `git -c` settings. The collector keeps
/// them; fixtures drop them so such settings cannot change their commits.
const COMMAND_CONFIG_ENV_VARS: [&str; 2] = ["GIT_CONFIG_PARAMETERS", "GIT_CONFIG_COUNT"];

/// Variables that break fixture commands when inherited although the installed
/// Git may not list them: Git 2.39 refuses to run `rev-parse`, including the
/// `--local-env-vars` query itself, while `GIT_INTERNAL_SUPER_PREFIX` is set,
/// and a pre-receive hook's `GIT_QUARANTINE_PATH` forbids ref updates.
const UNLISTED_ENV_VARS: [&str; 2] = ["GIT_INTERNAL_SUPER_PREFIX", "GIT_QUARANTINE_PATH"];

/// The repository-selecting variables as the installed Git reports them.
#[track_caller]
fn installed_repository_env_vars() -> Vec<String> {
    let mut query = Command::new("git");

    for name in UNLISTED_ENV_VARS {
        query.env_remove(name);
    }

    run(query, &["rev-parse", "--local-env-vars"])
        .lines()
        .map(Into::into)
        .collect()
}

/// A command for `program` that inherits none of the variables through which
/// an invoking Git process selects a repository. The names come from the
/// installed Git rather than the collector, so fixtures stay isolated even if
/// the collector's list is wrong.
#[track_caller]
fn isolated(program: &Path) -> Command {
    let mut command = Command::new(program);

    for name in installed_repository_env_vars() {
        command.env_remove(name);
    }

    for name in UNLISTED_ENV_VARS {
        command.env_remove(name);
    }

    command
}

/// A Git command in `root` that writes fixture history deterministically.
#[track_caller]
fn fixture_git(root: &Path) -> Command {
    let mut command = isolated(Path::new("git"));
    command.current_dir(root);

    for name in COMMAND_CONFIG_ENV_VARS {
        command.env_remove(name);
    }

    command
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
        .env("GIT_AUTHOR_DATE", "2020-01-02T00:30:00+01:00");
    command
}

#[track_caller]
fn run(mut command: Command, args: &[&str]) -> String {
    let output = command.args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[track_caller]
fn git(root: &Path, args: &[&str]) -> String {
    run(fixture_git(root), args)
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
fn the_collector_clears_every_repository_variable_the_installed_git_lists() {
    let command = history::git_command(Path::new("."));

    let removed: Vec<_> = command
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();

    for name in installed_repository_env_vars() {
        let expected = !COMMAND_CONFIG_ENV_VARS.contains(&name.as_str());
        assert_eq!(removed.contains(&name), expected, "{name}");
    }
}

#[test]
fn history_never_reads_a_repository_selected_by_the_environment() {
    let decoy = tempdir().unwrap();

    // A decoy with a commit: a leaking HEAD probe would then see a HEAD where
    // the isolated test expects an unborn one.
    git(decoy.path(), &["init", "-b", "decoy"]);
    git(decoy.path(), &["commit", "--allow-empty", "-m", "Decoy"]);
    let tip = git(decoy.path(), &["rev-parse", "HEAD"]);
    let git_dir = decoy.path().join(".git");
    let config = fs::read(git_dir.join("config")).unwrap();

    // Only the child sees the decoy, so concurrently running tests are
    // unaffected. The child keeps this process's working directory, so a
    // relative temporary directory setting resolves the same way in both.
    let output = isolated(&env::current_exe().unwrap())
        .env("GIT_DIR", &git_dir)
        .args(["--exact", ISOLATED_TEST, "--test-threads=1"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        output.status.success(),
        "{}\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    assert!(stdout.contains("1 passed"), "{stdout}");

    // A leaking `git init` would rewrite the decoy's configuration, and
    // leaking fixture commits would advance its branch.
    assert_eq!(git(decoy.path(), &["rev-parse", "HEAD"]), tip);
    assert_eq!(fs::read(git_dir.join("config")).unwrap(), config);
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
