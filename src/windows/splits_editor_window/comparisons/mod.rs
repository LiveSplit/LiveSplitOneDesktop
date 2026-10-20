//! Comparison menus, prompt configuration and generated copy names.
//!
//! The controller supplies scoped core-editor borrows and owns native dialog
//! delivery and shell reconstruction. Callers supply
//! the event-time language and preserve authored comparison names exactly.

mod command;
pub use command::ComparisonsCommand;

use crate::{
    file_dialog,
    localization::{Label, resolve},
    window_commands::SplitsEditorWindowCommand,
    windows::{MessageDialogKind, TextPromptDialogConfig, TextPromptSubmit},
};
use livesplit_core::{
    Lang, Run, RunEditor,
    run::{editor::cleaning::CleanUp as SumOfBestCleanUp, parser::composite},
};
use livesplit_gui::{
    PopupSourceId,
    widgets::{PopupMenuEntry, PopupMenuHandle, WidgetUpdate},
};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

#[derive(Clone, Copy)]
pub enum ComparisonHeaderMenuAction {
    Rename,
    Copy,
    Remove,
}

impl ComparisonHeaderMenuAction {
    pub const fn id(self) -> usize {
        match self {
            Self::Rename => 0,
            Self::Copy => 1,
            Self::Remove => 2,
        }
    }

    pub const fn from_id(id: usize) -> Option<Self> {
        match id {
            0 => Some(Self::Rename),
            1 => Some(Self::Copy),
            2 => Some(Self::Remove),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum ComparisonsMenuAction {
    Add,
    Import,
    GenerateGoal,
    Copy,
}

impl ComparisonsMenuAction {
    pub const fn id(self) -> usize {
        match self {
            Self::Add => 0,
            Self::Import => 1,
            Self::GenerateGoal => 2,
            Self::Copy => 3,
        }
    }

    pub const fn from_id(id: usize) -> Option<Self> {
        match id {
            0 => Some(Self::Add),
            1 => Some(Self::Import),
            2 => Some(Self::GenerateGoal),
            3 => Some(Self::Copy),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum CleaningMenuAction {
    ClearOnlyHistory,
    ClearAllTimes,
    CleanSumOfBest,
}

impl CleaningMenuAction {
    pub const fn id(self) -> usize {
        match self {
            Self::ClearOnlyHistory => 0,
            Self::ClearAllTimes => 1,
            Self::CleanSumOfBest => 2,
        }
    }

    pub const fn from_id(id: usize) -> Option<Self> {
        match id {
            0 => Some(Self::ClearOnlyHistory),
            1 => Some(Self::ClearAllTimes),
            2 => Some(Self::CleanSumOfBest),
            _ => None,
        }
    }
}

pub fn build_comparison_header_menu_entries(lang: Lang) -> Vec<PopupMenuEntry> {
    vec![
        PopupMenuEntry::action(
            ComparisonHeaderMenuAction::Rename.id(),
            resolve(Label::RenameComparison, lang),
        ),
        PopupMenuEntry::action(
            ComparisonHeaderMenuAction::Copy.id(),
            resolve(Label::CopyComparison, lang),
        ),
        PopupMenuEntry::action(
            ComparisonHeaderMenuAction::Remove.id(),
            resolve(Label::RemoveComparison, lang),
        ),
    ]
}

pub fn build_comparisons_menu_entries(lang: Lang) -> Vec<PopupMenuEntry> {
    vec![
        PopupMenuEntry::action(
            ComparisonsMenuAction::Add.id(),
            resolve(Label::AddComparison, lang),
        )
        .with_tooltip(resolve(Label::AddComparisonDescription, lang)),
        PopupMenuEntry::action(
            ComparisonsMenuAction::Import.id(),
            resolve(Label::ImportComparison, lang),
        )
        .with_tooltip(resolve(Label::ImportComparisonDescription, lang)),
        PopupMenuEntry::action(
            ComparisonsMenuAction::GenerateGoal.id(),
            resolve(Label::GenerateGoalComparison, lang),
        )
        .with_tooltip(resolve(Label::GenerateGoalComparisonDescription, lang)),
        PopupMenuEntry::action(
            ComparisonsMenuAction::Copy.id(),
            resolve(Label::CopyComparison, lang),
        )
        .with_tooltip(resolve(Label::CopyComparisonDescription, lang)),
    ]
}

pub fn build_cleaning_menu_entries(lang: Lang) -> Vec<PopupMenuEntry> {
    vec![
        PopupMenuEntry::action(
            CleaningMenuAction::ClearOnlyHistory.id(),
            resolve(Label::ClearOnlyHistory, lang),
        )
        .with_tooltip(resolve(Label::ClearOnlyHistoryDescription, lang)),
        PopupMenuEntry::action(
            CleaningMenuAction::ClearAllTimes.id(),
            resolve(Label::ClearAllTimes, lang),
        )
        .with_tooltip(resolve(Label::ClearAllTimesDescription, lang)),
        PopupMenuEntry::action(
            CleaningMenuAction::CleanSumOfBest.id(),
            resolve(Label::CleanSumOfBest, lang),
        )
        .with_tooltip(resolve(Label::CleanSumOfBestDescription, lang)),
    ]
}

pub fn comparison_name_prompt_config(
    title: Label,
    description: Label,
    confirm_label: Label,
    submit: TextPromptSubmit,
    default_value: String,
    lang: Lang,
) -> TextPromptDialogConfig {
    TextPromptDialogConfig {
        title: resolve(title, lang).to_owned(),
        description: resolve(description, lang).to_owned(),
        label: resolve(Label::ComparisonName, lang).to_owned(),
        placeholder: resolve(Label::ComparisonName, lang).to_owned(),
        default_value,
        confirm_label: resolve(confirm_label, lang).to_owned(),
        submit,
    }
}

pub fn next_copy_comparison_name(comparison_name: &str, lang: Lang) -> String {
    let copy_suffix = resolve(Label::CopySuffix, lang);

    if let Some(prefix) = comparison_name.strip_suffix(copy_suffix) {
        return format!("{prefix}{copy_suffix} 2");
    }

    if let Some((prefix, number)) = comparison_name.rsplit_once(&format!("{copy_suffix} "))
        && let Ok(copy_number) = number.parse::<u32>()
    {
        return format!("{prefix}{copy_suffix} {}", copy_number + 1);
    }

    format!("{comparison_name}{copy_suffix}")
}

/// Comparison menus keep the target captured when a header is opened. Only this
/// component resolves that target; table views receive explicit menu inputs.
pub struct ComparisonsEditor {
    pub comparisons_menu: PopupMenuHandle,
    pub comparisons_menu_source: PopupSourceId,
    pub cleaning_menu: PopupMenuHandle,
    pub cleaning_menu_source: PopupSourceId,
    pub comparison_header_menu: PopupMenuHandle,
    pub comparison_header_menu_source: PopupSourceId,
    pub comparison_header_menu_name: Rc<RefCell<Option<String>>>,
}

impl ComparisonsEditor {
    pub fn menu_action(
        &self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<ComparisonsMenuAction> {
        let livesplit_gui::PopupValue::Menu(id) =
            result.for_source(&self.comparisons_menu_source)?
        else {
            return None;
        };
        ComparisonsMenuAction::from_id(id)
    }

    pub fn cleaning_action(
        &self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<CleaningMenuAction> {
        let livesplit_gui::PopupValue::Menu(id) = result.for_source(&self.cleaning_menu_source)?
        else {
            return None;
        };
        CleaningMenuAction::from_id(id)
    }

    pub fn header_action(
        &self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<(ComparisonHeaderMenuAction, String)> {
        let livesplit_gui::PopupValue::Menu(id) =
            result.for_source(&self.comparison_header_menu_source)?
        else {
            return None;
        };
        let action = ComparisonHeaderMenuAction::from_id(id)?;
        // Take only after validating the result, preserving the target selected
        // when the header opened rather than consulting a later hovered cell.
        let name = self.comparison_header_menu_name.borrow_mut().take()?;
        Some((action, name))
    }

    pub fn choose_comparison_import_run(
        &self,
        current_splits_path: Option<PathBuf>,
        lang: Lang,
    ) -> Result<Option<(Run, String)>, String> {
        let Some(path) = file_dialog::with_initial_path(
            rfd::FileDialog::new()
                .set_title(resolve(Label::OpenSplitsTitle, lang))
                .add_filter(resolve(Label::LiveSplitSplits, lang), &["lss"])
                .add_filter(resolve(Label::AllFiles, lang), &["*"]),
            current_splits_path.as_deref(),
        )
        .pick_file() else {
            return Ok(None);
        };

        let file = std::fs::read(&path).map_err(|error| error.to_string())?;
        let parsed =
            composite::parse(&file, Some(path.as_path())).map_err(|error| error.to_string())?;
        let default_name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map_or_else(String::new, ToOwned::to_owned);
        Ok(Some((parsed.run, default_name)))
    }

    pub fn comparison_import_update(
        &self,
        result: Result<Option<(Run, String)>, String>,
        lang: Lang,
    ) -> WidgetUpdate<SplitsEditorWindowCommand> {
        // A failed read/parse and a successful import are exclusive outcomes.
        // Return either dialog directly, rather than leaving an error to compete
        // with another menu action through a window-owned handoff slot.
        match result {
            Ok(Some((run, default_name))) => {
                WidgetUpdate::redraw_with(SplitsEditorWindowCommand::OpenTextPromptDialog {
                    config: comparison_name_prompt_config(
                        Label::ImportComparison,
                        Label::ImportComparisonPrompt,
                        Label::Import,
                        TextPromptSubmit::Import { run: Box::new(run) },
                        default_name,
                        lang,
                    ),
                })
            }
            Ok(None) => WidgetUpdate::redraw(),
            Err(description) => {
                WidgetUpdate::redraw_with(SplitsEditorWindowCommand::OpenMessageDialog {
                    title: resolve(Label::OpenSplitsFailedTitle, lang).to_owned(),
                    description,
                    kind: MessageDialogKind::Error,
                })
            }
        }
    }

    pub fn copy_comparison_name(
        &self,
        editor: &mut RunEditor,
        comparison_name: String,
        lang: Lang,
    ) -> Result<(), String> {
        let new_name = next_copy_comparison_name(&comparison_name, lang);
        editor
            .copy_comparison(&comparison_name, &new_name)
            .map_err(|_| resolve(Label::CopyComparisonError, lang).to_owned())?;
        Ok(())
    }

    pub fn clear_history(&self, editor: &mut RunEditor) {
        editor.clear_history();
    }
    pub fn clear_times(&self, editor: &mut RunEditor) {
        editor.clear_times();
    }
    pub fn apply_sum_of_best_clean_up(
        &self,
        editor: &mut RunEditor,
        lang: Lang,
        clean_up: SumOfBestCleanUp,
    ) {
        editor.clean_sum_of_best(lang).apply(clean_up);
    }
}
