//! Read only the marked release notes from the desktop checkout. Source
//! archives have no history. Git emits NUL-delimited fields so multiline
//! Markdown and localized messages retain their original whitespace.
//!
//! Every Git command runs on the repository at the root it is given, never on
//! one selected by the invoking process's environment (see [`git_command`]).

use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

pub struct Entry {
    pub commit: String,
    pub timestamp: i64,
    pub messages: Vec<(String, String)>,
}

pub struct History {
    pub head: Option<String>,
    pub entries: Vec<Entry>,
    pub inputs: Vec<PathBuf>,
}

/// Variables through which an invoking Git process selects its repository.
/// Hooks and `git rebase --exec` export them (`GIT_DIR` at least), and they take
/// precedence over the working directory. A build or test run from such a
/// process would otherwise read, and for the test fixtures even rewrite, the
/// invoking repository instead of the one at `root`.
///
/// This is the list `git rev-parse --local-env-vars` prints, kept here rather
/// than queried so that every command does not first spawn another Git process.
/// Like Git's own handling of commands in another repository
/// (`prepare_other_repo_env`), it leaves out `GIT_CONFIG_PARAMETERS` and
/// `GIT_CONFIG_COUNT`: those carry command-scoped `git -c` settings, such as a
/// `safe.directory` a shared checkout needs, rather than a repository. It adds
/// `GIT_INTERNAL_SUPER_PREFIX`, which Git 2.39 still lists (2.40 no longer
/// does) and which makes that version refuse to run `rev-parse` when
/// inherited. The about_build tests check this list against the installed Git.
const REPOSITORY_ENV_VARS: [&str; 14] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
    "GIT_INTERNAL_SUPER_PREFIX",
];

/// A Git command for the repository containing `root`, isolated from any
/// repository the invoking process selected through its environment.
pub fn git_command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(root);

    for name in REPOSITORY_ENV_VARS {
        command.env_remove(name);
    }

    command
}

fn git(root: &Path, args: &[&str]) -> io::Result<String> {
    let output = git_command(root).args(args).output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

fn messages(body: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut current = None;
    let mut text = String::new();
    let finish = |locale, text: &str, result: &mut Vec<(String, String)>| {
        if let Some(locale) = locale
            && !text.trim().is_empty()
        {
            if let Some((_, previous)) = result.iter_mut().find(|(key, _)| *key == locale) {
                *previous = text.trim().into();
            } else {
                result.push((locale, text.trim().into()));
            }
        }
    };
    for line in body.lines() {
        let marker = line.strip_prefix("Changelog").and_then(|rest| {
            if let Some(message) = rest.strip_prefix(':') {
                return Some(("en", message));
            }
            let (locale, rest) = rest.trim_start().strip_prefix('(')?.split_once(')')?;
            Some((locale, rest.strip_prefix(':')?))
        });
        if let Some((locale, message)) = marker {
            finish(current.replace(locale.to_owned()), &text, &mut result);
            text.clear();
            text.push_str(message.trim_start());
        } else if current.is_some() {
            text.push('\n');
            text.push_str(line);
        }
    }
    finish(current, &text, &mut result);
    result
}

pub fn read(root: &Path) -> io::Result<History> {
    let mut history = History {
        head: None,
        entries: Vec::new(),
        inputs: Vec::new(),
    };
    // Git otherwise walks above an unpacked source tree and can accidentally
    // attribute the containing repository's private history to this binary.
    if !root.join(".git").exists() {
        return Ok(history);
    }
    let git_path = |name| {
        git(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", name],
        )
        .map(|path| PathBuf::from(path.trim_end()))
    };
    let head_path = git_path("HEAD")?;
    let head_contents = std::fs::read_to_string(&head_path)?;
    history.inputs.push(head_path);
    if let Some(reference) = head_contents.trim().strip_prefix("ref: ") {
        let reference = git_path(reference)?;
        // A packed branch acquires a loose ref on its next commit. Watch its
        // directory until the file exists, including in linked worktrees.
        let watched = reference.ancestors().find(|path| path.exists());
        history.inputs.extend(watched.map(Path::to_owned));
    }
    for name in ["packed-refs", "shallow"] {
        let path = git_path(name)?;
        if path.exists() {
            history.inputs.push(path);
        }
    }
    // An initialized source tree can be waiting for its first commit. Git
    // returns 1 with --quiet for an absent revision; preserve diagnostics for
    // an inaccessible or damaged checkout.
    let head = git_command(root)
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .output()?;
    if head.status.code() == Some(1) {
        return Ok(history);
    }
    if !head.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&head.stderr).trim(),
        ));
    }
    history.head = Some(
        String::from_utf8(head.stdout)
            .map_err(io::Error::other)?
            .trim()
            .into(),
    );
    let log = git(
        root,
        &[
            "log",
            "--no-notes",
            "--encoding=UTF-8",
            "--no-show-signature",
            "-10",
            "-z",
            "--format=%H%x00%at%x00%B",
            "--extended-regexp",
            "--grep=^Changelog([[:space:]]*\\([^)]+\\))?:",
            "HEAD",
            "--",
        ],
    )?;
    let mut fields = log.strip_suffix('\0').unwrap_or(&log).split('\0');
    while let Some(commit) = fields.next().filter(|s| !s.is_empty()) {
        let invalid = || io::Error::other("incomplete Git changelog record");
        let timestamp = fields
            .next()
            .ok_or_else(invalid)?
            .parse()
            .map_err(io::Error::other)?;
        let messages = messages(fields.next().ok_or_else(invalid)?);
        if !messages.is_empty() {
            history.entries.push(Entry {
                commit: commit.into(),
                timestamp,
                messages,
            });
        }
    }
    Ok(history)
}
