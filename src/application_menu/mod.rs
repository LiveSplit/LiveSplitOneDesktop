//! Windowless application-menu sections, controls and file commands.
//!
//! The model owns command identities and enablement, not localization, icons,
//! native popup state or command effects. Callers supply an immutable timer/run
//! snapshot; comparison indices retain their existing selection-time meaning.

use livesplit_core::{TimingMethod, timing::TimerPhase};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    EditSplits,
    NewSplits,
    OpenSplits,
    SaveSplits,
    SaveSplitsAs,
    EditLayout,
    NewLayout,
    OpenLayout,
    SaveLayout,
    SaveLayoutAs,
    StartTimer,
    Split,
    Reset,
    UndoSplit,
    SkipSplit,
    TogglePause,
    UndoAllPauses,
    Settings,
    About,
    Exit,
    SetComparison(usize),
    SetTimingMethod(TimingMethod),
}

/// Snapshot captured only for menu opening or resolving a comparison selection.
/// Owned names release the timer read lock before localization or popup effects.
pub struct State {
    pub current_phase: TimerPhase,
    pub current_split_index: Option<usize>,
    pub segment_count: usize,
    pub current_comparison: String,
    pub comparisons: Vec<String>,
    pub current_timing_method: TimingMethod,
}

/// Sections are separated by one divider; their order is independent of rendering.
#[derive(Clone, Copy)]
pub enum Section {
    Timer,
    Comparison,
    Files,
    Application,
    Exit,
}

impl Section {
    pub const ORDER: [Self; 5] = [
        Self::Timer,
        Self::Comparison,
        Self::Files,
        Self::Application,
        Self::Exit,
    ];
}

/// Pause and Resume share a command but have distinct presentation identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerControl {
    Split,
    UndoSplit,
    Pause,
    Resume,
    Reset,
    SkipSplit,
    UndoAllPauses,
}

impl TimerControl {
    pub const fn action(self) -> Command {
        match self {
            Self::Split => Command::Split,
            Self::UndoSplit => Command::UndoSplit,
            Self::Pause | Self::Resume => Command::TogglePause,
            Self::Reset => Command::Reset,
            Self::SkipSplit => Command::SkipSplit,
            Self::UndoAllPauses => Command::UndoAllPauses,
        }
    }
}

#[derive(Clone, Copy)]
pub struct TimerButton {
    pub control: TimerControl,
    pub enabled: bool,
}

/// An inactive run has a text action; active attempts use the six-button grid.
/// Keeping these alternatives explicit prevents presenting both at once.
pub enum TimerMenu {
    Start,
    Controls([TimerButton; 6]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileTarget {
    Splits,
    Layout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOperation {
    Edit,
    New,
    Open,
    Save,
    SaveAs,
}

impl FileOperation {
    pub const ORDER: [Self; 5] = [Self::Edit, Self::New, Self::Open, Self::Save, Self::SaveAs];
}

/// Both file menus use the same operation order; only editing Splits is gated.
/// Dirty state decorates the submenu and does not disable any save operation.
pub struct FileMenuDescription {
    pub target: FileTarget,
    pub dirty: bool,
    edit_enabled: bool,
}

pub struct FileMenuCommand {
    pub action: Command,
    pub enabled: bool,
}

impl FileMenuDescription {
    pub fn command(&self, operation: FileOperation) -> FileMenuCommand {
        use Command as Action;
        use FileOperation::{Edit, New, Open, Save, SaveAs};
        use FileTarget::{Layout, Splits};

        FileMenuCommand {
            action: match (self.target, operation) {
                (Splits, Edit) => Action::EditSplits,
                (Splits, New) => Action::NewSplits,
                (Splits, Open) => Action::OpenSplits,
                (Splits, Save) => Action::SaveSplits,
                (Splits, SaveAs) => Action::SaveSplitsAs,
                (Layout, Edit) => Action::EditLayout,
                (Layout, New) => Action::NewLayout,
                (Layout, Open) => Action::OpenLayout,
                (Layout, Save) => Action::SaveLayout,
                (Layout, SaveAs) => Action::SaveLayoutAs,
            },
            enabled: operation != Edit || self.edit_enabled,
        }
    }
}

impl State {
    pub fn timer_menu(&self) -> TimerMenu {
        if self.current_phase == TimerPhase::NotRunning {
            return TimerMenu::Start;
        }

        // Availability is decided per control:
        // Undo/Skip inspect the run position separately from the pause/split phase.
        // Reset and Undo All Pauses remain callable for every active attempt.
        TimerMenu::Controls([
            TimerButton {
                control: TimerControl::Split,
                enabled: self.current_phase == TimerPhase::Running,
            },
            TimerButton {
                control: TimerControl::UndoSplit,
                enabled: self.current_phase == TimerPhase::Ended
                    || self.current_split_index.is_some_and(|index| index > 0),
            },
            TimerButton {
                control: if self.current_phase == TimerPhase::Paused {
                    TimerControl::Resume
                } else {
                    TimerControl::Pause
                },
                enabled: matches!(self.current_phase, TimerPhase::Running | TimerPhase::Paused),
            },
            TimerButton {
                control: TimerControl::Reset,
                enabled: true,
            },
            TimerButton {
                control: TimerControl::SkipSplit,
                enabled: self
                    .current_split_index
                    .is_some_and(|index| index + 1 < self.segment_count),
            },
            TimerButton {
                control: TimerControl::UndoAllPauses,
                enabled: true,
            },
        ])
    }

    pub fn file_menus(
        &self,
        splits_modified: bool,
        layout_modified: bool,
    ) -> [FileMenuDescription; 2] {
        [
            FileMenuDescription {
                target: FileTarget::Splits,
                dirty: splits_modified,
                edit_enabled: self.current_phase == TimerPhase::NotRunning,
            },
            FileMenuDescription {
                target: FileTarget::Layout,
                dirty: layout_modified,
                edit_enabled: true,
            },
        ]
    }
}
