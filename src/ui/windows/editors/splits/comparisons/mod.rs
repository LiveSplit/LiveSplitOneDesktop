//! Comparison menus, prompt configuration and generated copy names.
//!
//! The controller supplies scoped core-editor borrows and owns native dialog
//! delivery and shell reconstruction. Callers supply
//! the event-time language and preserve authored comparison names exactly.

mod command;
use crate::{
    localization::{Label, resolve},
    storage::documents::{self as document, Kind},
    ui::{
        commands::{PromptDialogConfig, SplitsEditorWindowCommand},
        document_errors,
        windows::{MessageDialogKind, TextPromptDialogConfig, TextPromptSubmit},
    },
};
pub use command::ComparisonsCommand;
use livesplit_core::{Lang, Run, RunEditor, run::editor::cleaning::CleanUp as SumOfBestCleanUp};
use livesplit_gui::{
    PopupSourceId, PopupValue,
    file_chooser::FileChooser,
    widgets::{PopupMenuEntry, PopupMenuHandle, Update},
};
use std::{cell::RefCell, collections::HashSet, path::Path, rc::Rc};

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
        default_value,
        confirm_label: resolve(confirm_label, lang).to_owned(),
        submit,
    }
}

/// The prompt for the target time from which the editor generates a goal
/// comparison.
pub fn goal_comparison_prompt_config(lang: Lang) -> TextPromptDialogConfig {
    TextPromptDialogConfig {
        title: resolve(Label::GenerateGoalComparison, lang).to_owned(),
        description: resolve(Label::GenerateGoalComparisonPrompt, lang).to_owned(),
        label: resolve(Label::Time, lang).to_owned(),
        default_value: String::new(),
        confirm_label: resolve(Label::Generate, lang).to_owned(),
        submit: TextPromptSubmit::GenerateGoal,
    }
}

/// The prompt that renames `comparison_name`. It starts with the current name,
/// and its submission carries that name as the comparison to rename.
pub fn rename_comparison_prompt_config(
    comparison_name: String,
    lang: Lang,
) -> TextPromptDialogConfig {
    TextPromptDialogConfig {
        title: resolve(Label::RenameComparison, lang).to_owned(),
        description: format!("{} {comparison_name}", resolve(Label::Current, lang)),
        label: resolve(Label::NewName, lang).to_owned(),
        default_value: comparison_name.clone(),
        confirm_label: resolve(Label::Rename, lang).to_owned(),
        submit: TextPromptSubmit::RenameComparison {
            old_name: comparison_name,
        },
    }
}

pub fn next_copy_comparison_name(comparison_name: &str, lang: Lang) -> String {
    let copy_suffix = resolve(Label::CopySuffix, lang);

    if comparison_name.ends_with(copy_suffix) {
        return format!("{comparison_name} 2");
    }

    // An out-of-range counter can be part of an authored name. Keep it
    // intact and append the ordinary suffix when it cannot be incremented.
    if let Some((base, number)) = comparison_name.rsplit_once(' ')
        && base.ends_with(copy_suffix)
        && let Ok(number) = number.parse::<u64>()
        && let Some(next) = number.checked_add(1)
    {
        return format!("{base} {next}");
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
    /// The comparison and cleaning menus. The column header menu starts empty;
    /// the table header fills it when it opens for a comparison column.
    pub fn new(lang: Lang) -> Self {
        Self {
            comparisons_menu: PopupMenuHandle::new(build_comparisons_menu_entries(lang)),
            comparisons_menu_source: PopupSourceId::new(),
            cleaning_menu: PopupMenuHandle::new(build_cleaning_menu_entries(lang)),
            cleaning_menu_source: PopupSourceId::new(),
            comparison_header_menu: PopupMenuHandle::new(Vec::new()),
            comparison_header_menu_source: PopupSourceId::new(),
            comparison_header_menu_name: Rc::new(RefCell::new(None)),
        }
    }

    pub fn menu_action(
        &self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<ComparisonsMenuAction> {
        let PopupValue::Menu(id) = result.for_source(&self.comparisons_menu_source)? else {
            return None;
        };

        ComparisonsMenuAction::from_id(id)
    }

    pub fn cleaning_action(
        &self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<CleaningMenuAction> {
        let PopupValue::Menu(id) = result.for_source(&self.cleaning_menu_source)? else {
            return None;
        };

        CleaningMenuAction::from_id(id)
    }

    pub fn header_action(
        &self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<(ComparisonHeaderMenuAction, String)> {
        let PopupValue::Menu(id) = result.for_source(&self.comparison_header_menu_source)? else {
            return None;
        };

        let action = ComparisonHeaderMenuAction::from_id(id)?;
        // Take only after validating the result, preserving the target selected
        // when the header opened rather than consulting a later hovered cell.
        let name = self.comparison_header_menu_name.borrow_mut().take()?;
        Some((action, name))
    }

    /// The chooser for splits to import a comparison from, starting at the
    /// current splits.
    pub fn import_chooser(current_splits_path: Option<&Path>, lang: Lang) -> FileChooser {
        FileChooser::open(resolve(Label::OpenSplitsTitle, lang))
            .filter(
                resolve(Label::LiveSplitSplits, lang),
                &[Kind::Splits.native_extension()],
            )
            .filter(resolve(Label::AllFiles, lang), &["*"])
            .initial_path(current_splits_path)
    }

    /// The run to import from the chosen splits, and the comparison name it
    /// suggests, or why it cannot be read.
    pub fn read_import_run(path: &Path, lang: Lang) -> Result<(Run, String), String> {
        let (run, _) = document::read_run(path)
            .map_err(|error| document_errors::open_error_text(&error, lang).into_owned())?;
        let default_name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map_or_else(String::new, ToOwned::to_owned);
        Ok((run, default_name))
    }

    pub fn comparison_import_update(
        &self,
        result: Result<(Run, String), String>,
        lang: Lang,
    ) -> Update<SplitsEditorWindowCommand> {
        // A failed read/parse and a successful import are exclusive outcomes.
        // Return either dialog directly, rather than leaving an error to compete
        // with another menu action through a window-owned handoff slot.
        match result {
            Ok((run, default_name)) => {
                Update::redraw_with(SplitsEditorWindowCommand::OpenPromptDialog(
                    PromptDialogConfig::Text(comparison_name_prompt_config(
                        Label::ImportComparison,
                        Label::ImportComparisonPrompt,
                        Label::Import,
                        TextPromptSubmit::Import { run: Rc::new(run) },
                        default_name,
                        lang,
                    )),
                ))
            }
            Err(description) => Update::redraw_with(SplitsEditorWindowCommand::OpenMessageDialog {
                title: resolve(Label::OpenSplitsFailedTitle, lang).to_owned(),
                description,
                kind: MessageDialogKind::Error,
            }),
        }
    }

    pub fn copy_comparison_name(
        &self,
        editor: &mut RunEditor,
        comparison_name: &str,
        lang: Lang,
    ) -> Result<(), String> {
        let mut new_name = next_copy_comparison_name(comparison_name, lang);
        if editor.run().comparisons().any(|name| name == new_name) {
            // Only a collision needs an index. Borrow the names so finding a
            // gap in a long series of copies doesn't rescan the run each time.
            let occupied: HashSet<_> = editor.run().comparisons().collect();
            while occupied.contains(new_name.as_str()) {
                new_name = next_copy_comparison_name(&new_name, lang);
            }
        }

        editor
            .copy_comparison(comparison_name, &new_name)
            .map_err(|_| resolve(Label::CopyComparisonError, lang).to_owned())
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
