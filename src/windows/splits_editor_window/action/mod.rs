//! Shell command envelopes, live button labels and editor tab identities.
//!
//! The controller owns run mutations and dialog dispatch; widgets own layout and
//! popup publication. Feature command contracts own their exhaustive label matches;
//! the envelope supplies its explicit language reader at the button boundary.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::splits_editor_window::{
        auto_splitter::AutoSplitterCommand,
        comparisons::ComparisonsCommand,
        segments::{EditorRowTarget, SegmentCommand},
        variables::VariablesCommand,
    },
};
use livesplit_core::TimingMethod;
use livesplit_gui::widgets::ButtonData;

#[derive(Clone, PartialEq, Eq)]
pub enum SplitsEditorCommand {
    Segments(SegmentCommand),
    AutoSplitter(AutoSplitterCommand),
    Comparisons(ComparisonsCommand),
    Variables(VariablesCommand),
    ConfirmClose,
    CancelClose,
}

// Live button data outlives content refreshes. Keep its read-only language input
// separate from command identity so translated labels never invalidate action caches.
#[derive(Clone)]
pub struct SplitsEditorAction {
    pub command: SplitsEditorCommand,
    language: LanguageHandle,
}

impl SplitsEditorCommand {
    pub fn with_language(self, language: &LanguageHandle) -> SplitsEditorAction {
        SplitsEditorAction {
            command: self,
            language: language.clone(),
        }
    }
}

impl ButtonData for SplitsEditorAction {
    fn label(&self) -> &str {
        let lang = self.language.get();

        match &self.command {
            SplitsEditorCommand::Segments(command) => command.label(lang),
            SplitsEditorCommand::AutoSplitter(command) => command.label(lang),
            SplitsEditorCommand::Comparisons(command) => command.label(lang),
            SplitsEditorCommand::Variables(command) => command.label(lang),
            SplitsEditorCommand::ConfirmClose => resolve(Label::Ok, lang),
            SplitsEditorCommand::CancelClose => resolve(Label::Cancel, lang),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplitsEditorTab {
    RealTime,
    GameTime,
    Variables,
    AutoSplitter,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplitsEditorSidePanelKind {
    Segments,
    Variables,
    AutoSplitter,
}

impl SplitsEditorTab {
    pub const fn index(self) -> usize {
        match self {
            Self::RealTime => 0,
            Self::GameTime => 1,
            Self::Variables => 2,
            Self::AutoSplitter => 3,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::GameTime,
            2 => Self::Variables,
            3 => Self::AutoSplitter,
            _ => Self::RealTime,
        }
    }

    pub const fn from_timing_method(method: TimingMethod) -> Self {
        match method {
            TimingMethod::RealTime => Self::RealTime,
            TimingMethod::GameTime => Self::GameTime,
        }
    }

    pub const fn timing_method(self) -> Option<TimingMethod> {
        match self {
            Self::RealTime => Some(TimingMethod::RealTime),
            Self::GameTime => Some(TimingMethod::GameTime),
            Self::Variables => None,
            Self::AutoSplitter => None,
        }
    }

    pub const fn side_panel_kind(self) -> SplitsEditorSidePanelKind {
        match self {
            // Both timing tabs share the same actions, so keep their controls
            // and keyboard focus when only the timing method changes.
            Self::RealTime | Self::GameTime => SplitsEditorSidePanelKind::Segments,
            Self::Variables => SplitsEditorSidePanelKind::Variables,
            Self::AutoSplitter => SplitsEditorSidePanelKind::AutoSplitter,
        }
    }
}

impl EditorRowTarget {
    pub fn select(self) -> SplitsEditorCommand {
        match self {
            Self::Segment(index) => {
                SplitsEditorCommand::Segments(SegmentCommand::SelectSegment(index))
            }
            Self::Group(index) => SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(index)),
        }
    }
}

#[cfg(test)]
mod tests;
