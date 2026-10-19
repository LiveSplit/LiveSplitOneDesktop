//! Typed window requests, dialog configurations and owned workflow responses.
//!
//! These values carry intent and owned data, not window storage or native effects.
//! Callers translate them on the UI thread after releasing the content borrow.
//! Fixed-window requests identify their destination by type; dynamic dialogs carry
//! their own key. The application sequences close, persistence and dialog effects.
//! Dialog continuations are acyclic workflow responses, never arbitrary commands.

use std::path::PathBuf;

use livesplit_core::{HotkeyConfig, Lang, Run, TimingMethod};
use livesplit_gui::WindowKey;

use crate::{
    appearance::ThemePreference, the_run::TheRunSettings,
    timer_command_sink::ResetRequestCompletion,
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
pub(crate) enum SettingsWindowCommand {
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
        the_run: TheRunSettings,
    },
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
    Close,
}

/// Requests produced by the layout editor; close explicitly commits or discards.
#[derive(Clone)]
pub(crate) enum LayoutEditorWindowCommand {
    Close {
        apply: bool,
    },
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
}

/// About content may dismiss itself without choosing another window's key.
#[derive(Clone)]
pub(crate) enum AboutWindowCommand {
    Close,
}

#[derive(Clone, PartialEq, Eq)]
pub enum MainWindowAction {
    NewSplits,
    OpenSplits,
    SaveSplits,
    NewLayout,
    OpenLayout,
    SaveLayout,
    PreviousComparison,
    NextComparison,
    SetComparison(String),
    ToggleTimingMethod,
    SetTimingMethod(TimingMethod),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainWindowWorkflow {
    Reset,
    NewSplits,
    OpenSplits,
    NewLayout,
    OpenLayout,
    Exit,
}

#[derive(Clone, Copy, Default)]
pub struct MainWindowDialogState {
    pub current_attempt_has_new_best_times: bool,
    pub splits_modified: bool,
    pub layout_modified: bool,
}

#[derive(Clone)]
pub struct MainWindowWorkflowState {
    pub workflow: MainWindowWorkflow,
    pub update_times: Option<bool>,
    pub reset_performed: bool,
    pub reset_completion: Option<ResetRequestCompletion>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SumOfBestCleaningDecision {
    Apply,
    Skip,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogButtonLabel {
    Ok,
    Yes,
    No,
    Cancel,
}

impl DialogButtonLabel {
    pub fn resolve(self, lang: livesplit_core::Lang) -> &'static str {
        match self {
            Self::Ok => crate::localization::resolve(crate::localization::Label::Ok, lang),
            Self::Yes => crate::localization::resolve(crate::localization::Label::Yes, lang),
            Self::No => crate::localization::resolve(crate::localization::Label::No, lang),
            Self::Cancel => crate::localization::resolve(crate::localization::Label::Cancel, lang),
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
    Import { run: Box<Run> },
    GenerateGoal,
    Copy,
    RenameComparison { old_name: String },
}

#[derive(Clone)]
pub struct TextPromptDialogConfig {
    pub title: String,
    pub description: String,
    pub label: String,
    pub placeholder: String,
    pub default_value: String,
    pub confirm_label: String,
    pub submit: TextPromptSubmit,
}

/// Auxiliary content that the main-window menu may open.
/// An arbitrary logical key is not a valid menu destination.
#[derive(Clone, Copy)]
pub(crate) enum AuxiliaryWindow {
    SplitsEditor,
    LayoutEditor,
    Settings,
    About,
}

/// Main-window requests that require application-owned windows or workflows.
#[derive(Clone)]
pub(crate) enum MainWindowCommand {
    OpenWindow(AuxiliaryWindow),
    BeginWorkflow(MainWindowWorkflow),
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
}

/// Splits-editor effects; applying always carries a run and cancelling never does.
/// Live auto-splitter selection retains its existing independent preview semantics.
#[derive(Clone)]
pub(crate) enum SplitsEditorWindowCommand {
    OpenMessageDialog {
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
    OpenTextPromptDialog {
        config: TextPromptDialogConfig,
    },
    BeginSumOfBestCleaning,
    Apply {
        run: Box<Run>,
        auto_splitter_path: Option<PathBuf>,
    },
    Cancel,
    ApplyAutoSplitterSelection {
        auto_splitter_path: Option<PathBuf>,
    },
}

/// A deferred workflow decision supplied by the application, then echoed by a
/// dialog. Keeping this acyclic removes recursive command allocation and prevents
/// buttons from applying unrelated preferences or issuing arbitrary window effects.
#[derive(Clone)]
pub enum DialogContinuation {
    CancelMainWindowWorkflow(MainWindowWorkflowState),
    ConfirmMainWindowReset(MainWindowWorkflowState),
    ConfirmMainWindowSaveSplits {
        state: MainWindowWorkflowState,
        save: bool,
    },
    ConfirmMainWindowSaveLayout {
        state: MainWindowWorkflowState,
        save: bool,
    },
    RespondSumOfBestCleaning(SumOfBestCleaningDecision),
}

/// Close this dialog before applying its optional workflow response. The producer
/// must supply its own dynamic key; native event identity is checked by the runtime.
#[derive(Clone)]
pub(crate) struct MessageDialogCommand {
    pub dialog: WindowKey,
    pub next: Option<DialogContinuation>,
}

/// Text-prompt submission retains its dialog until validation succeeds. A failure
/// may open a child error dialog, while Close discards the unsubmitted text.
#[derive(Clone)]
pub(crate) enum TextPromptCommand {
    Submit {
        dialog: WindowKey,
        submit: TextPromptSubmit,
        text: String,
    },
    Close(WindowKey),
}
