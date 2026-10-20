//! Feature-local editing intents and their caller-resolved button labels.
//!
//! These values own no widgets, core editor or window. The shell wraps them for
//! dispatch; UI controllers apply them through scoped feature/domain borrows.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::windows::splits_editor_window) enum ComparisonsCommand {
    MoveComparison(usize, usize),
    OpenComparisonsMenu,
    OpenCleaningMenu,
}

impl ComparisonsCommand {
    pub(in crate::windows::splits_editor_window) fn label(&self, lang: Lang) -> &'static str {
        match self {
            Self::MoveComparison(_, _) => "",
            Self::OpenComparisonsMenu => resolve(Label::ComparisonsMenu, lang),
            Self::OpenCleaningMenu => resolve(Label::CleaningMenu, lang),
        }
    }
}
