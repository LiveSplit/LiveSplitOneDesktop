//! Feature-local editing intents and their caller-resolved button labels.
//!
//! These values own no widgets, core editor or window. The shell wraps them for
//! dispatch; UI controllers apply them through scoped feature/domain borrows.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        auto_splitter_form::panel::SettingsButtons,
        windows::editors::splits::shell::action::{SplitsEditorAction, SplitsEditorCommand},
    },
};
use livesplit_core::Lang;

#[derive(Clone, PartialEq, Eq)]
pub enum AutoSplitterCommand {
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
    pub fn label(&self, lang: Lang) -> &'static str {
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

impl SettingsButtons for SplitsEditorAction {
    fn reset(language: &LanguageHandle) -> Self {
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ResetAutoSplitterSettings)
            .with_language(language)
    }

    fn choose_file(key: String, language: &LanguageHandle) -> Self {
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitterSettingFile(key))
            .with_language(language)
    }
}
