//! Windowless application-menu sections, controls and file commands.
//!
//! The model owns command identities, localized labels and availability, not
//! icons, native menu state or command effects. Callers supply an immutable
//! timer/run snapshot and a resolved language. Comparison indices retain their
//! existing selection-time meaning; refresh native menu caches when state changes.

use crate::localization::{Label, resolve};
use livesplit_core::{Lang, TimingMethod, timing::TimerPhase};

#[cfg(test)]
pub mod tests;

/// Application actions shared by menu renderers, independent of native item IDs.
/// Comparison indices must be resolved against the current run at dispatch time.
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

/// Borrowed, renderer-independent command metadata; resolving it allocates nothing.
/// File labels are relative to their Splits/Layout group. Comparison names are
/// authored content and remain unchanged by localization.
#[derive(Clone, Copy)]
pub struct Description<'a> {
    pub command: Command,
    pub label: &'a str,
    pub enabled: bool,
    pub selected: bool,
    pub disabled_reason: Option<&'static str>,
}

/// Snapshot captured for menu opening, changed native publications or comparison
/// selection. Unchanged cache checks borrow live state without copying names.
/// Owned names release the timer read lock before localization or popup effects.
pub struct State {
    pub current_phase: TimerPhase,
    pub current_split_index: Option<usize>,
    pub segment_count: usize,
    pub current_comparison: String,
    pub comparisons: Vec<String>,
    pub current_timing_method: TimingMethod,
    pub splits_modified: bool,
    pub layout_modified: bool,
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
    pub label: &'static str,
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
}

impl FileMenuDescription {
    pub fn command(&self, operation: FileOperation) -> Command {
        use FileOperation::{Edit, New, Open, Save, SaveAs};
        use FileTarget::{Layout, Splits};

        match (self.target, operation) {
            (Splits, Edit) => Command::EditSplits,
            (Splits, New) => Command::NewSplits,
            (Splits, Open) => Command::OpenSplits,
            (Splits, Save) => Command::SaveSplits,
            (Splits, SaveAs) => Command::SaveSplitsAs,
            (Layout, Edit) => Command::EditLayout,
            (Layout, New) => Command::NewLayout,
            (Layout, Open) => Command::OpenLayout,
            (Layout, Save) => Command::SaveLayout,
            (Layout, SaveAs) => Command::SaveLayoutAs,
        }
    }
}

impl State {
    /// Describe a command for this snapshot. A missing comparison returns `None`
    /// rather than inventing a label or mapping its index to another command.
    pub fn describe(&self, command: Command, lang: Lang) -> Option<Description<'_>> {
        if let Command::SetComparison(index) = command {
            let comparison = self.comparisons.get(index)?;
            return Some(Description {
                command,
                label: comparison,
                enabled: true,
                selected: comparison == &self.current_comparison,
                disabled_reason: None,
            });
        }

        self.describe_fixed(command, lang)
    }

    // Fixed controls borrow only immutable translation tables. Preserve that
    // lifetime for icon-button labels/tooltips instead of allocating owned
    // strings or unnecessarily tying those labels to the run snapshot.
    fn describe_fixed(&self, command: Command, lang: Lang) -> Option<Description<'static>> {
        let label = match command {
            Command::EditSplits | Command::EditLayout => Label::Edit,
            Command::NewSplits | Command::NewLayout => Label::New,
            Command::OpenSplits | Command::OpenLayout => Label::Open,
            Command::SaveSplits | Command::SaveLayout => Label::Save,
            Command::SaveSplitsAs | Command::SaveLayoutAs => Label::SaveAs,
            Command::StartTimer => Label::StartTimer,
            Command::Split => Label::Split,
            Command::Reset => Label::Reset,
            Command::UndoSplit => Label::UndoSplit,
            Command::SkipSplit => Label::SkipSplit,
            Command::TogglePause => {
                if self.current_phase == TimerPhase::Paused {
                    Label::Resume
                } else {
                    Label::Pause
                }
            }
            Command::UndoAllPauses => Label::UndoAllPauses,
            Command::Settings => Label::Settings,
            Command::About => Label::About,
            Command::Exit => Label::Exit,
            Command::SetTimingMethod(TimingMethod::RealTime) => Label::RealTime,
            Command::SetTimingMethod(TimingMethod::GameTime) => Label::GameTime,
            Command::SetComparison(_) => return None,
        };

        let enabled = self.enabled(command);

        Some(Description {
            command,
            label: resolve(label, lang),
            enabled,
            selected: matches!(command, Command::SetTimingMethod(method) if method == self.current_timing_method),
            disabled_reason: (command == Command::EditSplits && !enabled)
                .then(|| resolve(Label::EditWhileRunningError, lang)),
        })
    }

    // Keep availability here rather than repeating timer-phase checks in each
    // renderer. The control grid and standalone native items then agree even
    // for commands hidden by the context menu while no attempt is running.
    fn enabled(&self, command: Command) -> bool {
        match command {
            Command::StartTimer | Command::EditSplits => {
                self.current_phase == TimerPhase::NotRunning
            }
            Command::Split => self.current_phase == TimerPhase::Running,
            Command::UndoSplit => {
                self.current_phase == TimerPhase::Ended
                    || self.current_split_index.is_some_and(|index| index > 0)
            }
            Command::TogglePause => {
                matches!(self.current_phase, TimerPhase::Running | TimerPhase::Paused)
            }
            Command::Reset | Command::UndoAllPauses => self.current_phase != TimerPhase::NotRunning,
            Command::SkipSplit => self
                .current_split_index
                .is_some_and(|index| index + 1 < self.segment_count),
            Command::SetComparison(index) => index < self.comparisons.len(),
            Command::NewSplits
            | Command::OpenSplits
            | Command::SaveSplits
            | Command::SaveSplitsAs
            | Command::EditLayout
            | Command::NewLayout
            | Command::OpenLayout
            | Command::SaveLayout
            | Command::SaveLayoutAs
            | Command::Settings
            | Command::About
            | Command::Exit
            | Command::SetTimingMethod(_) => true,
        }
    }

    pub fn timer_menu(&self, lang: Lang) -> TimerMenu {
        if self.current_phase == TimerPhase::NotRunning {
            return TimerMenu::Start;
        }

        // Availability is decided per control:
        // Undo/Skip inspect the run position separately from the pause/split phase.
        // Reset and Undo All Pauses remain callable for every active attempt.
        TimerMenu::Controls(
            [
                TimerControl::Split,
                TimerControl::UndoSplit,
                if self.current_phase == TimerPhase::Paused {
                    TimerControl::Resume
                } else {
                    TimerControl::Pause
                },
                TimerControl::Reset,
                TimerControl::SkipSplit,
                TimerControl::UndoAllPauses,
            ]
            .map(|control| {
                let description = self
                    .describe_fixed(control.action(), lang)
                    .expect("timer controls always have application-owned labels");

                TimerButton {
                    control,
                    label: description.label,
                    enabled: description.enabled,
                }
            }),
        )
    }

    pub fn file_menus(&self) -> [FileMenuDescription; 2] {
        [
            FileMenuDescription {
                target: FileTarget::Splits,
                dirty: self.splits_modified,
            },
            FileMenuDescription {
                target: FileTarget::Layout,
                dirty: self.layout_modified,
            },
        ]
    }
}
