//! Feature-local editing intents and their caller-resolved button labels.
//!
//! These values own no widgets, core editor or window. The shell wraps them for
//! dispatch; UI controllers apply them through scoped feature/domain borrows.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::windows::splits_editor_window) enum VariablesCommand {
    OpenAddVariablePrompt,
    RemoveCustomVariable(String),
}

impl VariablesCommand {
    pub(in crate::windows::splits_editor_window) fn label(&self, lang: Lang) -> &'static str {
        match self {
            Self::OpenAddVariablePrompt => resolve(Label::AddVariable, lang),
            Self::RemoveCustomVariable(_) => resolve(Label::Delete, lang),
        }
    }
}
