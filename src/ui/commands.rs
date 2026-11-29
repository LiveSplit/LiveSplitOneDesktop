//! Typed window requests, dialog configurations and owned workflow responses.
//!
//! These values carry intent and owned data, not window storage or native effects.
//! Callers translate them on the UI thread after releasing the content borrow.
//! Fixed-window requests identify their destination by type; dynamic dialogs carry
//! their own key. The application sequences close, persistence and dialog effects.
//! Dialog continuations are acyclic workflow responses, never arbitrary commands.

use crate::{
    localization,
    storage::{
        config::{appearance::ThemePreference, the_run::TheRunSettings},
        documents::{Kind, OpenRequest},
    },
    timer::commands::ResetRequestCompletion,
    ui::windows::{ImageRow, MainWindowFile, SplitsEditorFile},
    workflows::save_before_action::{SplitsSave, WorkflowStep},
};
use livesplit_core::{HotkeyConfig, Lang, Run, TimingMethod};
use livesplit_gui::{QuitCompletion, WindowKey, file_chooser::FileChooser};
use std::{path::PathBuf, rc::Rc};

pub use crate::workflows::{
    cleaning::SumOfBestCleaningDecision,
    save_before_action::{MainWindowDialogState, MainWindowWorkflow},
};

/// Presentation severity for an application-owned message dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageDialogKind {
    Info,
    Error,
    Question,
}

/// Requests produced by Settings; preview does not persist the supplied choices.
#[derive(Clone)]
pub enum SettingsWindowCommand {
    OpenTheRunSetup,
    /// Explicit user admission for the backend permission request and hook retry.
    RequestHotkeyAccess,
    PreviewUiPreferences {
        lang: Option<Lang>,
        theme: ThemePreference,
    },
    ApplySettings {
        hotkeys: HotkeyConfig,
        lang: Option<Lang>,
        theme: ThemePreference,
        always_on_top: bool,
        save_on_reset: bool,
        hardware_acceleration: bool,
        speedrun_com: bool,
        the_run: TheRunSettings,
    },
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
    /// Import a dropped file into the row, or open the chooser when no path was supplied.
    ChooseImage(ImageRow, Option<PathBuf>),
    Close,
}

/// Requests produced by the layout editor; close explicitly commits or discards.
#[derive(Clone)]
pub enum LayoutEditorWindowCommand {
    Close {
        apply: bool,
    },
    /// Import a dropped file into the row, or open the chooser when no path was supplied.
    ChooseImage(ImageRow, Option<PathBuf>),
}

/// Apply publishes pending settings to the same running module. Close discards
/// remaining edits and focus changes update timer hotkey registration.
#[derive(Clone)]
pub enum AutoSplitterWindowCommand {
    FocusChanged,
    Apply,
    Close,
    ChooseFile(FileChooser, String),
}

/// About delegates project, changelog and profile links to the application. Its window
/// stays open so a launcher failure can be delivered to the original owner.
#[derive(Clone)]
pub enum AboutWindowCommand {
    Close,
    OpenLink(String),
}

#[derive(Clone, PartialEq, Eq)]
pub enum MainWindowAction {
    NewSplits,
    SaveSplits(SplitsSave),
    NewLayout,
    SaveLayout,
    PreviousComparison,
    NextComparison,
    ToggleTimingMethod,
    SetTimingMethod(TimingMethod),
}

/// Application-owned delivery data stays outside the pure workflow. Dialogs
/// echo this value after closing, without resolving completion or doing I/O.
#[derive(Clone)]
pub struct MainWindowWorkflowResponse {
    pub step: WorkflowStep,
    pub completion: WorkflowCompletion,
}

/// Alternative dialog responses share one request. Closing the dialog drops
/// every unchosen response. If none continues the workflow, the waiting quit
/// or reset requester observes cancellation.
#[derive(Clone)]
pub enum WorkflowCompletion {
    None,
    Reset(ResetRequestCompletion),
    Quit(QuitCompletion),
    OpenDocument(OpenRequest),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogButtonLabel {
    RestartNow,
    Later,
    Ok,
    Yes,
    No,
    Cancel,
}

impl DialogButtonLabel {
    pub fn resolve(self, lang: livesplit_core::Lang) -> &'static str {
        match self {
            Self::RestartNow => localization::resolve(localization::Label::RestartNow, lang),
            Self::Later => localization::resolve(localization::Label::Later, lang),
            Self::Ok => localization::resolve(localization::Label::Ok, lang),
            Self::Yes => localization::resolve(localization::Label::Yes, lang),
            Self::No => localization::resolve(localization::Label::No, lang),
            Self::Cancel => localization::resolve(localization::Label::Cancel, lang),
        }
    }
}

#[derive(Clone)]
pub struct DialogButtonConfig {
    pub label: DialogButtonLabel,
    pub command: Option<DialogContinuation>,
}

impl DialogButtonConfig {
    pub fn new(label: DialogButtonLabel, command: Option<DialogContinuation>) -> Self {
        Self { label, command }
    }
}

#[derive(Clone)]
pub struct QuestionDialogConfig {
    pub title: String,
    pub description: String,
    pub buttons: Vec<DialogButtonConfig>,
    pub default_button: usize,
    pub cancel_button: Option<usize>,
}

#[derive(Clone)]
pub enum TextPromptSubmit {
    Add,
    AddVariable,
    /// The UI-thread prompt stays open after an invalid name. Its submit
    /// commands borrow the same immutable data through retries, even if the
    /// file changes while the user is choosing a name.
    Import {
        run: Rc<Run>,
    },
    GenerateGoal,
    RenameComparison {
        old_name: String,
    },
}

#[derive(Clone)]
pub struct TextPromptDialogConfig {
    pub title: String,
    pub description: String,
    /// Screen-reader name for the single input. The description above it
    /// already tells sighted users what to enter.
    pub label: String,
    pub default_value: String,
    pub confirm_label: String,
    pub submit: TextPromptSubmit,
}

#[derive(Clone)]
pub enum PromptDialogConfig {
    Text(TextPromptDialogConfig),
    /// The source names come from the editor draft when the dialog opens.
    /// Keep that order and those exact strings through selection and submission.
    CopyComparison {
        comparisons: Vec<String>,
    },
}

/// Auxiliary content that the main-window menu may open.
/// An arbitrary logical key is not a valid menu destination.
#[derive(Clone, Copy)]
pub enum AuxiliaryWindow {
    AutoSplitter,
    SplitsEditor,
    LayoutEditor,
    Settings,
    About,
}

/// Main-window requests that require application-owned windows or workflows.
#[derive(Clone)]
pub enum MainWindowCommand {
    OpenWindow(AuxiliaryWindow),
    BeginWorkflow(MainWindowWorkflow),
    /// Open a known splits or layout file, asking about unsaved changes as
    /// Open does.
    OpenKnown(Kind, PathBuf),
    /// Show this chooser and continue `MainWindowFile` with its answer. No
    /// workflow waits for it.
    ChooseFile(FileChooser, MainWindowFile),
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
}

/// Splits-editor effects; applying always carries a run and cancelling never does.
/// Auto-splitter edits remain in the editor until the application accepts that run.
#[derive(Clone)]
pub enum SplitsEditorWindowCommand {
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
    OpenPromptDialog(PromptDialogConfig),
    BeginSumOfBestCleaning,
    Apply {
        run: Box<Run>,
    },
    Cancel,
    /// Show this chooser and continue `SplitsEditorFile` with its answer.
    ChooseFile(FileChooser, SplitsEditorFile),
}

/// A deferred workflow decision supplied by the application, then echoed by a
/// dialog. Keeping this acyclic removes recursive command allocation and prevents
/// buttons from applying unrelated preferences or issuing arbitrary window effects.
#[derive(Clone)]
pub enum DialogContinuation {
    RestartApplication,
    ContinueMainWindowWorkflow(MainWindowWorkflowResponse),
    RespondSumOfBestCleaning(SumOfBestCleaningDecision),
}

/// Close this dialog before applying its optional workflow response. The producer
/// must supply its own dynamic key; native event identity is checked by the runtime.
#[derive(Clone)]
pub struct MessageDialogCommand {
    pub dialog: WindowKey,
    pub next: Option<DialogContinuation>,
}

/// Text-prompt submission retains its dialog until validation succeeds. A failure
/// may open a child error dialog, while Close discards the unsubmitted text.
#[derive(Clone)]
pub enum TextPromptCommand {
    Submit {
        dialog: WindowKey,
        submit: TextPromptSubmit,
        text: String,
    },
    CopyComparison {
        dialog: WindowKey,
        comparison: String,
    },
    Close(WindowKey),
}
