//! Feature-local editing intents and their caller-resolved button labels.
//!
//! These values own no widgets, core editor or window. The shell wraps them for
//! dispatch; UI controllers apply them through scoped feature/domain borrows.

use crate::{
    localization::{Label, resolve},
    ui::auto_splitter_form::panel::SectionCommand,
};
use livesplit_core::Lang;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, PartialEq, Eq)]
pub enum AutoSplitterCommand {
    ChooseAutoSplitter,
    DropModule(PathBuf),
    LoadAutoSplitterCatalog,
    DownloadAutoSplitter,
    DeactivateAutoSplitter,
    AutoSplitterWebsite(Arc<str>),
    CancelAutoSplitterDownload,
    ChooseAutoSplitterSettingFile(String),
    DropSettingFile(String, PathBuf),
    ResetAutoSplitterSettings,
    SetSection(SectionCommand),
}

impl AutoSplitterCommand {
    pub fn label(&self, lang: Lang) -> &'static str {
        match self {
            Self::ChooseAutoSplitter
            | Self::DropModule(_)
            | Self::ChooseAutoSplitterSettingFile(_)
            | Self::DropSettingFile(_, _) => resolve(Label::Open, lang),
            Self::LoadAutoSplitterCatalog => resolve(Label::LoadAutoSplitterCatalog, lang),
            Self::DownloadAutoSplitter => resolve(Label::ActivateAutoSplitter, lang),
            Self::DeactivateAutoSplitter => resolve(Label::DeactivateAutoSplitter, lang),
            Self::AutoSplitterWebsite(_) => resolve(Label::AutoSplitterWebsite, lang),
            Self::CancelAutoSplitterDownload => resolve(Label::Cancel, lang),
            Self::ResetAutoSplitterSettings => resolve(Label::ResetToDefaults, lang),
            Self::SetSection(command) => resolve(command.label(), lang),
        }
    }
}
