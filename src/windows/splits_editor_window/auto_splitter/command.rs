//! Feature-local editing intents and their caller-resolved button labels.
//!
//! These values own no widgets, core editor or window. The shell wraps them for
//! dispatch; UI controllers apply them through scoped feature/domain borrows.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::windows::splits_editor_window) enum AutoSplitterCommand {
    ChooseAutoSplitter,
    LoadAutoSplitterCatalog,
    DownloadAutoSplitter,
    DeactivateAutoSplitter,
    AutoSplitterWebsite,
    CancelAutoSplitterDownload,
    ChooseAutoSplitterSettingFile(String),
    ResetAutoSplitterSettings,
}

impl AutoSplitterCommand {
    pub(in crate::windows::splits_editor_window) fn label(&self, lang: Lang) -> &'static str {
        match self {
            Self::ChooseAutoSplitter => resolve(Label::Open, lang),
            Self::LoadAutoSplitterCatalog => resolve(Label::LoadAutoSplitterCatalog, lang),
            Self::DownloadAutoSplitter => resolve(Label::ActivateAutoSplitter, lang),
            Self::DeactivateAutoSplitter => resolve(Label::DeactivateAutoSplitter, lang),
            Self::AutoSplitterWebsite => resolve(Label::AutoSplitterWebsite, lang),
            Self::CancelAutoSplitterDownload => resolve(Label::Cancel, lang),
            Self::ChooseAutoSplitterSettingFile(_) => resolve(Label::Open, lang),
            Self::ResetAutoSplitterSettings => resolve(Label::ResetToDefaults, lang),
        }
    }
}
