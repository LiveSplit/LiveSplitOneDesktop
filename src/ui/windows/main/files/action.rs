//! Owned outcomes of the main window's file operations.
//! Native dialogs, persistence and workflow decisions live with their callers.
//! Errors leave the content borrow together with the operation result, so the
//! application can display them before returning from a failed workflow step.

use crate::{
    storage::documents::{AutoSplitterData, Saved},
    ui::commands::{MainWindowCommand, MessageDialogKind},
};
use std::{fmt::Display, rc::Rc};

/// No change is `Ok(FileAction::Unchanged)`; an I/O failure carries the localized
/// title and the underlying diagnostic. Neither result requires another UI event.
pub type FileActionResult = Result<FileAction, FileActionError>;

/// File effects leave the content borrow as explicit outcomes, including the
/// bytes a save wrote so a pending open never needs to reread the destination.
pub enum FileAction {
    Unchanged,
    Changed,
    /// A newly installed layout invalidates the open editor's row identities.
    LayoutReplaced,
    /// The attempt advanced before the confirmed save could take its snapshot.
    AttemptChanged,
    Saved(Saved, SaveEffect),
}

/// What the completed write means for a workflow waiting to discard this run.
pub enum SaveEffect {
    None,
    /// The layout reached disk and choosing its path also edited the run.
    Relinked,
    /// The confirmed splits write included these exact persistent fields.
    ConfirmedSplits(Rc<AutoSplitterData>),
}

impl FileAction {
    pub fn changed(&self) -> bool {
        !matches!(self, Self::Unchanged | Self::AttemptChanged)
    }
}

impl From<bool> for FileAction {
    fn from(changed: bool) -> Self {
        if changed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }
}

impl From<Saved> for FileAction {
    fn from(saved: Saved) -> Self {
        Self::Saved(saved, SaveEffect::None)
    }
}

pub struct FileActionError {
    title: String,
    description: String,
}

impl FileActionError {
    pub fn new(title: &str, error: impl Display) -> Self {
        Self {
            title: title.to_owned(),
            description: error.to_string(),
        }
    }

    pub fn into_command(self) -> MainWindowCommand {
        MainWindowCommand::OpenMessageDialog {
            title: self.title,
            description: self.description,
            kind: MessageDialogKind::Error,
        }
    }
}

/// Finish a file action synchronously after its content borrow has ended.
/// Reporting an error precedes the `false` return: save-before-reset/close
/// callers may stop there, without another content event or redraw callback.
pub fn finish_file_action(
    result: FileActionResult,
    report: impl FnOnce(MainWindowCommand),
) -> bool {
    match result {
        Ok(FileAction::LayoutReplaced) => {
            report(MainWindowCommand::LayoutReplaced);
            true
        }
        Ok(completed) => completed.changed(),
        Err(error) => {
            report(error.into_command());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    //! Failure delivery uses a real failing write without native windows, hotkeys
    //! or user configuration. The reporting callback stands in for owned dialogs.

    use crate::{
        localization::{self, Label, SUPPORTED_LANGUAGES},
        ui::windows::main::files::action::*,
    };

    use std::{env, fs};

    #[test]
    fn failed_save_reports_before_the_workflow_stops_and_cannot_leak_into_a_later_action() {
        // The test executable is a regular file, so appending a child path fails
        // on every supported platform without permissions or a writable fixture.
        let path = env::current_exe()
            .expect("the test harness has an executable path")
            .join("unwritable-splits.lss");

        for &lang in SUPPORTED_LANGUAGES {
            for label in [Label::SaveSplitsFailedTitle, Label::SaveLayoutFailedTitle] {
                let title = localization::resolve(label, lang);
                let error = fs::write(&path, b"fixture")
                    .expect_err("a regular executable cannot contain a child file");
                let diagnostic = error.to_string();
                let mut delivered = Vec::new();
                let completed =
                    finish_file_action(Err(FileActionError::new(title, error)), |error| {
                        delivered.push(error);
                    });
                assert!(!completed);
                let [
                    MainWindowCommand::OpenMessageDialog {
                        title: actual_title,
                        description,
                        kind: MessageDialogKind::Error,
                    },
                ] = delivered.as_slice()
                else {
                    panic!("the failure must deliver exactly one error before returning");
                };

                assert_eq!(actual_title, title);
                assert_eq!(description, &diagnostic);

                for completed in [true, false] {
                    assert_eq!(
                        finish_file_action(Ok(completed.into()), |_| {
                            panic!("success or cancellation must not replay a previous error");
                        }),
                        completed
                    );
                }
            }
        }
    }
}
