//! Native file choosers: what an application asks for and how the answer
//! comes back.
//!
//! This module owns the backend-neutral description of a chooser, the answer
//! and the handle that delivers it. Showing the chooser belongs to the
//! platform's file chooser backend, and blocking input to the application's
//! windows while one is open belongs to the runner. Applications start a
//! chooser through a window's [`NativeModalHost`](crate::NativeModalHost) and
//! drain the answer in `Application::on_background_work`.
//!
//! The answer always arrives later, never as the return value of the call
//! that shows the chooser. Some platforms run their choosers in a nested event
//! loop on the UI thread and have the answer as soon as the call returns. The
//! xdg desktop portal on Linux answers asynchronously, and the UI thread has
//! to keep running its event loop meanwhile: a compositor pings windows and
//! reports one that stops answering as not responding. One contract for both
//! keeps the application's workflows the same on every platform.

use crate::{BackgroundTask, WindowLevel};
use std::{
    cell::Cell,
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

#[cfg(test)]
mod tests;

/// Whether a chooser picks an existing file or names one to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
}

/// A named group of file name extensions the user can restrict the chooser
/// to, such as "LiveSplit Splits" for `lss`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    /// Extensions without the leading dot. `*` matches every file.
    pub extensions: Vec<String>,
}

/// Everything a native file chooser shows, in a form every backend can
/// translate. The caller supplies localized text; backends never add any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChooser {
    pub mode: Mode,
    pub title: String,
    /// In the order they are offered; the first one is selected initially.
    pub filters: Vec<Filter>,
    /// The directory the chooser starts in. None lets the platform choose.
    pub directory: Option<PathBuf>,
    /// The file name the chooser starts with selected or suggested.
    pub file_name: Option<String>,
    /// The label of the file format picker that macOS adds to a save chooser
    /// with several filters. Saving always has one, since the platform's own
    /// default is English.
    pub format_label: Option<String>,
}

impl FileChooser {
    pub fn open(title: impl Into<String>) -> Self {
        Self::new(Mode::Open, title.into(), None)
    }

    /// `format_label` names the file format picker some platforms show next
    /// to the file name, such as "Format:".
    pub fn save(title: impl Into<String>, format_label: impl Into<String>) -> Self {
        Self::new(Mode::Save, title.into(), Some(format_label.into()))
    }

    fn new(mode: Mode, title: String, format_label: Option<String>) -> Self {
        Self {
            mode,
            title,
            filters: Vec::new(),
            directory: None,
            file_name: None,
            format_label,
        }
    }

    /// Offer a filter after the ones already added.
    pub fn filter<E: AsRef<str>>(mut self, name: impl Into<String>, extensions: &[E]) -> Self {
        self.filters.push(Filter {
            name: name.into(),
            extensions: extensions
                .iter()
                .map(|extension| extension.as_ref().to_owned())
                .collect(),
        });
        self
    }

    /// Start where the path the UI currently shows is.
    ///
    /// Many open and save entry points are stateless buttons spread across
    /// independent windows, so relying on the platform to remember the last
    /// directory behaves inconsistently. Deriving the initial directory and
    /// file name from the value the user is editing gives every caller the
    /// same "reopen where I already am" behavior.
    ///
    /// Paths need not exist: an existing directory is opened itself, while any
    /// other path contributes its parent directory and file name. That matters
    /// for save flows and for editable path fields where the user may already
    /// have typed the next target. An empty path changes nothing.
    pub fn initial_path(mut self, current: Option<&Path>) -> Self {
        let Some(current) = current.filter(|path| !path.as_os_str().is_empty()) else {
            return self;
        };

        if current.is_dir() {
            self.directory = Some(current.to_owned());
            return self;
        }

        if let Some(parent) = current
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            self.directory = Some(parent.to_owned());
        }

        if let Some(file_name) = current.file_name().and_then(|name| name.to_str()) {
            self.file_name = Some(file_name.to_owned());
        }

        self
    }
}

/// How a chooser ended.
#[derive(Debug, PartialEq, Eq)]
pub enum FileChoice {
    Selected(PathBuf),
    /// The selected format supplied a missing extension after the dialog
    /// closed. The caller may create this file, but must never replace an
    /// entry that appeared without overwrite confirmation for this name.
    CreateNew(PathBuf),
    Cancelled,
    Failed(ChooserFailure),
}

/// Why a chooser ended without an answer to act on.
#[derive(Debug, PartialEq, Eq)]
pub struct ChooserFailure {
    /// What the application tells the user, in its own words.
    pub reason: FailureReason,
    /// What went wrong technically, for diagnostics. It may name protocol
    /// details or paths, so it is not meant for the user.
    pub detail: String,
}

impl ChooserFailure {
    pub fn new(reason: FailureReason, detail: impl fmt::Display) -> Self {
        Self {
            reason,
            detail: detail.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureReason {
    /// No chooser could be shown, such as without a desktop portal or once
    /// the requesting window is gone.
    Unavailable,
    /// The chooser was shown but ended without a usable answer, such as when
    /// the process showing it exited.
    Interrupted,
    /// The user chose something that is not a file on this computer, such as
    /// a location only the file manager can open.
    NotLocal,
}

/// A chooser that is open, or whose answer has not been taken yet.
///
/// While it exists, the runner withholds input from the application's windows
/// and an always-on-top owner is lowered, so it covers neither the chooser nor
/// applications the user switches to. Dropping it gives up on the answer and
/// closes a chooser that is still open where the platform allows it.
pub struct PendingFile {
    // Declared first, so a chooser still open is closed before the windows
    // accept input again.
    task: BackgroundTask<FileChoice>,
    _modal: ModalGuard,
}

impl PendingFile {
    pub(crate) fn new(task: BackgroundTask<FileChoice>, modal: ModalGuard) -> Self {
        Self {
            task,
            _modal: modal,
        }
    }

    /// The answer if it arrived, or the still pending chooser. Never waits.
    ///
    /// The handle is consumed with the answer, so the modal state has ended
    /// before the caller acts on it. Acting on an answer often shows the next
    /// chooser, such as opening a file after saving the previous one, and the
    /// runner tracks only one native modal: a guard still alive at that point
    /// would end the new chooser's input block when it was dropped.
    pub fn into_answer(mut self) -> Result<FileChoice, Self> {
        match self.task.take_result() {
            Some(Ok(choice)) => Ok(choice),
            // The backend's task panicked. There is no path to act on, but
            // the user asked for a chooser, so this is reported, not treated
            // as a cancellation.
            Some(Err(error)) => Ok(FileChoice::Failed(ChooserFailure::new(
                FailureReason::Interrupted,
                error,
            ))),
            None => Err(self),
        }
    }
}

/// Test support for dependents, enabled like
/// [`BackgroundExecutor::idle_for_tests`](crate::BackgroundExecutor).
#[cfg(any(test, feature = "test-support"))]
impl PendingFile {
    /// A chooser without a window that answers only if `executor` runs it,
    /// for tests of what waits for one. With an executor that never runs its
    /// work, it never answers.
    pub fn unanswered_for_tests(executor: &crate::BackgroundExecutor) -> Self {
        Self::new(
            executor.spawn(std::future::pending()),
            ModalGuard::open(
                ModalState::default(),
                Rc::new(Cell::new(WindowLevel::Normal)),
                Box::new(|_| {}),
            ),
        )
    }
}

/// Whether a native modal, such as a file chooser, is open, shared between
/// the runner and its windows' modal hosts on the UI thread.
#[derive(Clone, Default)]
pub(crate) struct ModalState(Rc<Cell<bool>>);

impl ModalState {
    pub(crate) fn is_open(&self) -> bool {
        self.0.get()
    }
}

/// Marks a native modal as open for its lifetime and keeps its owner lowered
/// if that is always on top.
///
/// The level is restored from the cell the runner keeps current: the runner
/// records level changes while a modal is open without applying them, so the
/// owner ends up at the level the application asked for last.
pub(crate) struct ModalGuard {
    state: ModalState,
    level: Rc<Cell<WindowLevel>>,
    /// Applies a level to the owner's native window, if it still exists.
    set_level: Box<dyn Fn(WindowLevel)>,
}

impl ModalGuard {
    /// The application shows one native modal at a time; the runner has a
    /// single flag, so a second one would end the first one's input block.
    pub(crate) fn open(
        state: ModalState,
        level: Rc<Cell<WindowLevel>>,
        set_level: Box<dyn Fn(WindowLevel)>,
    ) -> Self {
        debug_assert!(!state.is_open(), "only one native modal may be open");
        state.0.set(true);

        if level.get() == WindowLevel::AlwaysOnTop {
            set_level(WindowLevel::Normal);
        }

        Self {
            state,
            level,
            set_level,
        }
    }
}

impl Drop for ModalGuard {
    fn drop(&mut self) {
        self.state.0.set(false);

        // Only an always-on-top level differs from the lowered one. A window
        // that became normal meanwhile already is.
        if self.level.get() == WindowLevel::AlwaysOnTop {
            (self.set_level)(WindowLevel::AlwaysOnTop);
        }
    }
}
