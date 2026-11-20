//! Read only the marked release notes from the desktop checkout. Source
//! archives have no history. Git emits NUL-delimited fields so multiline
//! Markdown and localized messages retain their original whitespace.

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

fn git(root: &Path, args: &[&str]) -> io::Result<String> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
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
    let head = Command::new("git")
        .current_dir(root)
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
