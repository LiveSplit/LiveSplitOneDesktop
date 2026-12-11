//! Shell command envelopes, live button labels and editor tab identities.
//!
//! The controller owns run mutations and dialog dispatch; widgets own layout and
//! popup publication. Feature command contracts own their exhaustive label matches;
//! the envelope supplies its explicit language reader at the button boundary.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        auto_splitter_form::panel::{SectionCommand, SettingsButtons},
        windows::editors::splits::{
            auto_splitter::AutoSplitterCommand,
            comparisons::ComparisonsCommand,
            segments::{EditorRowTarget, SegmentCommand},
            speedrun_com::Command as SpeedrunComCommand,
            variables::VariablesCommand,
        },
    },
};
use livesplit_core::TimingMethod;
use livesplit_gui::widgets::ButtonData;

use std::path::PathBuf;

/// Identifies the run image to replace even when another row is selected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IconTarget {
    Game,
    Row(EditorRowTarget),
}

#[derive(Clone, PartialEq, Eq)]
pub enum SplitsEditorCommand {
    DropIcon(IconTarget, PathBuf),
    Segments(SegmentCommand),
    AutoSplitter(AutoSplitterCommand),
    Comparisons(ComparisonsCommand),
    Variables(VariablesCommand),
    SpeedrunCom(SpeedrunComCommand),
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

impl SettingsButtons for SplitsEditorAction {
    fn reset(language: &LanguageHandle) -> Self {
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ResetAutoSplitterSettings)
            .with_language(language)
    }

    fn choose_file(key: String, language: &LanguageHandle) -> Self {
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitterSettingFile(key))
            .with_language(language)
    }

    fn drop_file(key: String, path: PathBuf, language: &LanguageHandle) -> Self {
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::DropSettingFile(key, path))
            .with_language(language)
    }

    fn set_section(command: SectionCommand, language: &LanguageHandle) -> Self {
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::SetSection(command))
            .with_language(language)
    }
}

impl ButtonData for SplitsEditorAction {
    fn link_url(&self) -> Option<&str> {
        match &self.command {
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::AutoSplitterWebsite(url)) => {
                Some(url)
            }
            _ => None,
        }
    }

    fn label(&self) -> &str {
        let lang = self.language.get();

        match &self.command {
            SplitsEditorCommand::DropIcon(row, _) => resolve(
                match row {
                    IconTarget::Game => Label::ChooseGameIconTitle,
                    IconTarget::Row(_) => Label::SetSegmentIcon,
                },
                lang,
            ),
            SplitsEditorCommand::Segments(command) => command.label(lang),
            SplitsEditorCommand::AutoSplitter(command) => command.label(lang),
            SplitsEditorCommand::Comparisons(command) => command.label(lang),
            SplitsEditorCommand::Variables(command) => command.label(lang),
            SplitsEditorCommand::SpeedrunCom(command) => command.label(lang),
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
    Rules,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplitsEditorSidePanelKind {
    Segments,
    Variables,
    AutoSplitter,
    Rules,
}

impl SplitsEditorTab {
    /// Keep presentation order and index translation together. Rules remain
    /// beside Variables while downloads run; disabling integration removes only
    /// Rules, so Auto Splitter's control index changes without changing identity.
    pub const fn visible(speedrun_com_enabled: bool) -> &'static [Self] {
        if speedrun_com_enabled {
            &[
                Self::RealTime,
                Self::GameTime,
                Self::Variables,
                Self::Rules,
                Self::AutoSplitter,
            ]
        } else {
            &[
                Self::RealTime,
                Self::GameTime,
                Self::Variables,
                Self::AutoSplitter,
            ]
        }
    }

    pub fn index(self, speedrun_com_enabled: bool) -> usize {
        Self::visible(speedrun_com_enabled)
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize, speedrun_com_enabled: bool) -> Self {
        Self::visible(speedrun_com_enabled)
            .get(index)
            .copied()
            .unwrap_or(Self::RealTime)
    }

    pub const fn label(self) -> Label {
        match self {
            Self::RealTime => Label::RealTime,
            Self::GameTime => Label::GameTime,
            Self::Variables => Label::Variables,
            Self::Rules => Label::Rules,
            Self::AutoSplitter => Label::AutoSplitter,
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
            Self::Rules => None,
        }
    }

    pub const fn side_panel_kind(self) -> SplitsEditorSidePanelKind {
        match self {
            // Both timing tabs share the same actions, so keep their controls
            // and keyboard focus when only the timing method changes.
            Self::RealTime | Self::GameTime => SplitsEditorSidePanelKind::Segments,
            Self::Variables => SplitsEditorSidePanelKind::Variables,
            Self::AutoSplitter => SplitsEditorSidePanelKind::AutoSplitter,
            Self::Rules => SplitsEditorSidePanelKind::Rules,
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
