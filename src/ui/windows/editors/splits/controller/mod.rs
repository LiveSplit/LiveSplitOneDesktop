//! Run-editor actions, popup results and dialog bridging. The `window` child
//! implements the window traits, whose WindowWidget callbacks dispatch here.
//!
//! Synchronization with editor state belongs to the sibling sync module. Callers
//! dispatch on the UI thread and supply the live native theme; controller actions
//! return owned dialog commands in the same call as their operation result.

mod preferences;
mod window;

use crate::{
    localization::Label,
    storage::{config::Config, images},
    ui::{
        commands::{MessageDialogKind, PromptDialogConfig, SplitsEditorWindowCommand},
        image_chooser as file_dialog,
        windows::{
            TextPromptSubmit,
            editors::{
                navigation::Direction,
                splits::{
                    SplitsEditorWindow,
                    auto_splitter::AutoSplitterCommand,
                    comparisons::{
                        CleaningMenuAction, ComparisonHeaderMenuAction, ComparisonsCommand,
                        ComparisonsEditor, ComparisonsMenuAction, comparison_name_prompt_config,
                        goal_comparison_prompt_config, rename_comparison_prompt_config,
                    },
                    icon_menu::IconMenuAction,
                    segments::{EditorRowTarget, SegmentCommand},
                    shell::action::{IconTarget, SplitsEditorCommand},
                    variables::{VariablesCommand, custom_variable_prompt_config},
                },
            },
        },
    },
};
use livesplit_core::{
    Run, run::editor::cleaning::CleanUp as SumOfBestCleanUp, settings::Image as RunImage,
};
use livesplit_gui::{PopupResult, diagnostics, widgets::Update};

use std::path::PathBuf;

// This module owns the imperative controller side of the splits editor:
// commands, popup/menu handling, dialog bridging, and event dispatch. That is
// distinct from the synchronization rules in `sync.rs`, so separating the two
// keeps future edits from mixing "what action happened" with "how do we mirror
// the resulting state across widgets and the editor".

/// A menu command owned by the editor. Other popup results belong to the
/// widget that opened them, including text-field editing commands.
enum MenuAction {
    GameIcon(IconMenuAction),
    SegmentIcon(IconMenuAction, EditorRowTarget),
    Comparisons(ComparisonsMenuAction),
    Cleaning(CleaningMenuAction),
    Header(ComparisonHeaderMenuAction, String),
}

/// What a file the user chooses for the splits editor is for.
#[derive(Clone)]
pub enum SplitsEditorFile {
    GameIcon,
    SegmentIcon(EditorRowTarget),
    ImportComparison,
    AutoSplitter,
    /// The auto splitter's file setting with this key.
    AutoSplitterSetting(String),
}

impl SplitsEditorWindow {
    pub fn run(&self) -> &Run {
        self.editor.run()
    }

    fn menu_action(&self, result: &PopupResult) -> Option<MenuAction> {
        if let Some(action) = self.metadata.icon_action(result) {
            Some(MenuAction::GameIcon(action))
        } else if let Some((action, target)) = self.segments.segment_icon_menu.action(result) {
            Some(MenuAction::SegmentIcon(action, target))
        } else if let Some(action) = self.comparisons.menu_action(result) {
            Some(MenuAction::Comparisons(action))
        } else if let Some(action) = self.comparisons.cleaning_action(result) {
            Some(MenuAction::Cleaning(action))
        } else {
            self.comparisons
                .header_action(result)
                .map(|(action, name)| MenuAction::Header(action, name))
        }
    }

    fn apply_popup_result(
        &mut self,
        result: &PopupResult,
    ) -> Option<Update<SplitsEditorWindowCommand>> {
        let action = self.menu_action(result)?;
        // Menu delivery can bypass both the owner's left-click handler and a
        // field blur. Capture edits before a command reads or rebuilds the grid.
        self.commit_tab_inputs();

        Some(match action {
            MenuAction::GameIcon(action) => match action {
                IconMenuAction::SetIcon => self.choose_game_icon(),
                IconMenuAction::RemoveIcon => {
                    self.editor.remove_game_icon();
                    self.rebuild_root();
                    Update::redraw()
                }
            },
            MenuAction::SegmentIcon(action, row_index) => match action {
                IconMenuAction::SetIcon => self.choose_segment_icon(row_index),
                IconMenuAction::RemoveIcon => {
                    self.remove_segment_icon(row_index);
                    Update::redraw()
                }
            },
            MenuAction::Comparisons(action) => match action {
                ComparisonsMenuAction::Add => {
                    Update::redraw_with(SplitsEditorWindowCommand::OpenPromptDialog(
                        PromptDialogConfig::Text(comparison_name_prompt_config(
                            Label::AddComparison,
                            Label::AddComparisonPrompt,
                            Label::Add,
                            TextPromptSubmit::Add,
                            String::new(),
                            self.language.get(),
                        )),
                    ))
                }
                ComparisonsMenuAction::Import => {
                    Update::with_message(SplitsEditorWindowCommand::ChooseFile(
                        ComparisonsEditor::import_chooser(
                            self.config.read(Config::current_splits_path).as_deref(),
                            self.language.get(),
                        ),
                        SplitsEditorFile::ImportComparison,
                    ))
                }
                ComparisonsMenuAction::GenerateGoal => Update::redraw_with(
                    SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(
                        goal_comparison_prompt_config(self.language.get()),
                    )),
                ),
                ComparisonsMenuAction::Copy => {
                    Update::redraw_with(SplitsEditorWindowCommand::OpenPromptDialog(
                        PromptDialogConfig::CopyComparison {
                            comparisons: self
                                .editor
                                .run()
                                .comparisons()
                                .map(str::to_owned)
                                .collect(),
                        },
                    ))
                }
            },
            MenuAction::Cleaning(action) => match action {
                CleaningMenuAction::ClearOnlyHistory => {
                    self.clear_history();
                    Update::redraw()
                }
                CleaningMenuAction::ClearAllTimes => {
                    self.clear_times();
                    Update::redraw()
                }
                CleaningMenuAction::CleanSumOfBest => {
                    Update::redraw_with(SplitsEditorWindowCommand::BeginSumOfBestCleaning)
                }
            },
            MenuAction::Header(action, comparison_name) => match action {
                ComparisonHeaderMenuAction::Rename => Update::redraw_with(
                    SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(
                        rename_comparison_prompt_config(comparison_name, self.language.get()),
                    )),
                ),
                ComparisonHeaderMenuAction::Copy => {
                    match self.copy_comparison_name(&comparison_name) {
                        Ok(()) => Update::redraw(),
                        Err(description) => {
                            Update::redraw_with(SplitsEditorWindowCommand::OpenMessageDialog {
                                title: self.resolve(Label::CopyComparison).to_owned(),
                                description,
                                kind: MessageDialogKind::Error,
                            })
                        }
                    }
                }
                ComparisonHeaderMenuAction::Remove => {
                    self.editor.remove_comparison(&comparison_name);
                    self.rebuild_root();
                    Update::redraw()
                }
            },
        })
    }

    fn choose_game_icon(&self) -> Update<SplitsEditorWindowCommand> {
        self.choose_file(Label::ChooseGameIconTitle, SplitsEditorFile::GameIcon)
    }

    fn choose_segment_icon(&self, target: EditorRowTarget) -> Update<SplitsEditorWindowCommand> {
        self.choose_file(
            Label::ChooseSegmentIconTitle,
            SplitsEditorFile::SegmentIcon(target),
        )
    }

    fn choose_file(
        &self,
        title: Label,
        file: SplitsEditorFile,
    ) -> Update<SplitsEditorWindowCommand> {
        Update::with_message(SplitsEditorWindowCommand::ChooseFile(
            file_dialog::image_chooser(self.resolve(title), self.language.get()),
            file,
        ))
    }

    /// Continue `file` with the path the user chose.
    pub fn finish_file_choice(
        &mut self,
        file: SplitsEditorFile,
        path: PathBuf,
    ) -> Update<SplitsEditorWindowCommand> {
        match file {
            SplitsEditorFile::GameIcon => {
                self.apply_icon_selection(IconTarget::Game, images::read_image(&path))
            }
            SplitsEditorFile::SegmentIcon(target) => {
                self.apply_icon_selection(IconTarget::Row(target), images::read_image(&path))
            }
            SplitsEditorFile::ImportComparison => {
                let lang = self.language.get();
                self.comparisons
                    .comparison_import_update(ComparisonsEditor::read_import_run(&path, lang), lang)
            }
            SplitsEditorFile::AutoSplitter => {
                let mut edit = self.auto_splitter_edit();
                edit.select_auto_splitter(&path);
                if edit.sync_auto_splitter_selected_path() {
                    edit.refresh_auto_splitter_settings_panel();
                    edit.prepare_auto_splitter_path(path);
                }

                Update::redraw()
            }
            SplitsEditorFile::AutoSplitterSetting(key) => {
                let changed = self
                    .auto_splitter
                    .auto_splitter_settings
                    .select_auto_splitter_setting_file(&key, &path);
                let settings_changed = changed
                    && self
                        .auto_splitter_edit()
                        .sync_auto_splitter_settings_from_controls();

                Update::redraw_if(changed || settings_changed)
            }
        }
    }

    fn apply_icon_selection(
        &mut self,
        target: IconTarget,
        selection: Result<Vec<u8>, images::ReadError>,
    ) -> Update<SplitsEditorWindowCommand> {
        // A failed read is an actionable result of this chooser invocation.
        // Return its owned dialog before touching the run or its selection;
        // the application can present it after releasing this borrow.
        let bytes = match selection {
            Ok(bytes) => bytes,
            Err(error) => {
                return Update::redraw_with(SplitsEditorWindowCommand::OpenMessageDialog {
                    title: self.resolve(Label::FailedToOpenImageTitle).to_owned(),
                    description: error.to_string(),
                    kind: MessageDialogKind::Error,
                });
            }
        };

        let icon = RunImage::new(bytes.into(), RunImage::ICON);

        match target {
            IconTarget::Game => self.editor.set_game_icon(icon),
            IconTarget::Row(EditorRowTarget::Segment(index)) => {
                self.editor.select_only(index);
                self.editor.active_segment().set_icon(icon);
            }
            IconTarget::Row(EditorRowTarget::Group(index)) => {
                if let Err(error) = self.editor.set_segment_group_icon(index, icon) {
                    diagnostics::report(format_args!(
                        "Cannot set segment group {index} icon: {error}"
                    ));
                }
            }
        }

        self.rebuild_root();
        Update::redraw()
    }

    fn remove_segment_icon(&mut self, target: EditorRowTarget) {
        match target {
            EditorRowTarget::Segment(index) => {
                self.editor.select_only(index);
                self.editor.active_segment().remove_icon();
            }
            EditorRowTarget::Group(index) => {
                if let Err(error) = self.editor.remove_segment_group_icon(index) {
                    diagnostics::report(format_args!(
                        "Cannot remove segment group {index} icon: {error}"
                    ));
                }
            }
        }

        self.rebuild_root();
    }

    pub fn copy_comparison_name(&mut self, comparison_name: &str) -> Result<(), String> {
        self.comparisons.copy_comparison_name(
            &mut self.editor,
            comparison_name,
            self.language.get(),
        )?;
        self.rebuild_root();
        Ok(())
    }

    fn clear_history(&mut self) {
        self.comparisons.clear_history(&mut self.editor);
        self.rebuild_root();
    }

    fn clear_times(&mut self) {
        self.comparisons.clear_times(&mut self.editor);
        self.rebuild_root();
    }

    pub fn apply_sum_of_best_clean_up(&mut self, clean_up: SumOfBestCleanUp) {
        self.comparisons.apply_sum_of_best_clean_up(
            &mut self.editor,
            self.language.get(),
            clean_up,
        );

        self.rebuild_root();
    }

    pub fn submit_text_prompt(
        &mut self,
        submit: TextPromptSubmit,
        text: String,
    ) -> Result<(), String> {
        let result = match submit {
            TextPromptSubmit::Add => self
                .editor
                .add_comparison(text)
                .map_err(|_| self.resolve(Label::ComparisonAddError).to_owned()),
            TextPromptSubmit::AddVariable => {
                self.editor.add_custom_variable(text);
                Ok(())
            }
            TextPromptSubmit::Import { run } => self
                .editor
                .import_comparison(&run, &text)
                .map_err(|_| self.resolve(Label::ComparisonAddError).to_owned()),
            TextPromptSubmit::GenerateGoal => self
                .editor
                .parse_and_generate_goal_comparison(&text, self.language.get())
                .map_err(|_| self.resolve(Label::GenerateGoalComparisonError).to_owned()),
            TextPromptSubmit::RenameComparison { old_name } => self
                .editor
                .rename_comparison(&old_name, &text)
                .map_err(|_| {
                    self.resolve(Label::ComparisonNameInvalidOrExists)
                        .to_owned()
                }),
        };

        if result.is_ok() {
            self.rebuild_root();
        }

        result
    }

    fn navigate(&mut self, direction: Direction) -> Update<SplitsEditorWindowCommand> {
        let Some(next) = self.shell.history.step(direction, self.shell.active_tab) else {
            return Update::none();
        };
        self.activate_tab(next);
        Update::redraw()
    }

    fn handle_action(&mut self, action: SplitsEditorCommand) -> Update<SplitsEditorWindowCommand> {
        // An accessible button or menu can activate while the current cell
        // still has focus. Commit its draft before the command changes rows.
        self.commit_tab_inputs();

        match action {
            SplitsEditorCommand::DropIcon(target, path) => {
                self.apply_icon_selection(target, images::read_dropped_image(&path))
            }
            SplitsEditorCommand::Segments(command) => self.handle_segments_command(command),
            SplitsEditorCommand::AutoSplitter(command) => self.handle_autosplitter_command(command),
            SplitsEditorCommand::Comparisons(command) => self.handle_comparisons_command(command),
            SplitsEditorCommand::Variables(command) => self.handle_variables_command(command),
            SplitsEditorCommand::SpeedrunCom(command) => self.handle_speedrun_command(command),
            SplitsEditorCommand::ConfirmClose => {
                if !self.auto_splitter.catalog.confirm_enabled.get() {
                    return Update::none();
                }

                let mut run = self.editor.run().clone();
                self.auto_splitter_edit()
                    .apply_auto_splitter_settings_to_run(&mut run);
                Update::redraw_with(SplitsEditorWindowCommand::Apply { run: Box::new(run) })
            }
            SplitsEditorCommand::CancelClose => {
                Update::redraw_with(SplitsEditorWindowCommand::Cancel)
            }
        }
    }

    fn handle_segments_command(
        &mut self,
        action: SegmentCommand,
    ) -> Update<SplitsEditorWindowCommand> {
        match action {
            SegmentCommand::SelectGroup(index)
            | SegmentCommand::ToggleGroup(index)
            | SegmentCommand::SelectGroupRange(index) => {
                let result = match action {
                    SegmentCommand::SelectGroup(_) => self.editor.select_segment_group(index),
                    SegmentCommand::ToggleGroup(_) => {
                        self.editor.toggle_segment_group_selection(index)
                    }
                    _ => self.editor.select_segment_group_range(index),
                };

                if let Err(error) = result {
                    diagnostics::report(format_args!(
                        "Cannot change segment group {index} selection: {error}"
                    ));
                }

                let state = self.editor_state();
                self.segments_edit()
                    .sync_selection_state_from_editor(&state);
                Update::redraw()
            }
            SegmentCommand::CreateGroup => {
                if self
                    .editor
                    .create_segment_group_from_selection(None::<String>)
                    .is_ok()
                {
                    self.rebuild_root();
                }

                Update::redraw()
            }
            SegmentCommand::RemoveGroup => {
                if self.editor.remove_selected_segment_groups().is_ok() {
                    self.rebuild_root();
                }

                Update::redraw()
            }
            SegmentCommand::SelectSegment(index) => {
                self.editor.select_only(index);
                let state = self.editor_state();
                self.segments_edit()
                    .sync_selection_state_from_editor(&state);
                Update::redraw()
            }
            SegmentCommand::SelectSegmentAdditionally(index) => {
                self.editor.select_additionally(index);
                let state = self.editor_state();
                self.segments_edit()
                    .sync_selection_state_from_editor(&state);
                Update::redraw()
            }
            SegmentCommand::SelectSegmentRange(index) => {
                self.editor.select_range(index);
                let state = self.editor_state();
                self.segments_edit()
                    .sync_selection_state_from_editor(&state);
                Update::redraw()
            }
            SegmentCommand::UnselectSegment(index) => {
                self.editor.unselect(index);
                let state = self.editor_state();
                self.segments_edit()
                    .sync_selection_state_from_editor(&state);
                Update::redraw()
            }
            SegmentCommand::InsertSegmentAbove => {
                self.editor.insert_segment_above();
                self.rebuild_root();
                Update::redraw()
            }
            SegmentCommand::InsertSegmentBelow => {
                self.editor.insert_segment_below();
                self.rebuild_root();
                Update::redraw()
            }
            SegmentCommand::RemoveSegments => {
                self.editor.remove_segments();
                self.rebuild_root();
                Update::redraw()
            }
            SegmentCommand::MoveSegmentsUp => {
                self.segments.forget_unfinished();
                self.editor.move_segments_up();
                self.rebuild_root();
                Update::redraw()
            }
            SegmentCommand::MoveSegmentsDown => {
                self.segments.forget_unfinished();
                self.editor.move_segments_down();
                self.rebuild_root();
                Update::redraw()
            }
        }
    }

    fn handle_autosplitter_command(
        &mut self,
        action: AutoSplitterCommand,
    ) -> Update<SplitsEditorWindowCommand> {
        match action {
            // A drop is a completed choice, not a series of typed edits.
            // In particular, start module preparation without the typing debounce.
            AutoSplitterCommand::DropModule(path) => {
                self.finish_file_choice(SplitsEditorFile::AutoSplitter, path)
            }
            AutoSplitterCommand::DropSettingFile(key, path) => {
                self.finish_file_choice(SplitsEditorFile::AutoSplitterSetting(key), path)
            }
            AutoSplitterCommand::ChooseAutoSplitter => {
                Update::with_message(SplitsEditorWindowCommand::ChooseFile(
                    self.auto_splitter_edit().auto_splitter_chooser(),
                    SplitsEditorFile::AutoSplitter,
                ))
            }
            AutoSplitterCommand::LoadAutoSplitterCatalog => {
                self.auto_splitter_edit().load_auto_splitter_catalog();
                Update::redraw()
            }
            AutoSplitterCommand::DeactivateAutoSplitter => {
                self.auto_splitter_edit().deactivate_auto_splitter();
                Update::redraw()
            }
            AutoSplitterCommand::AutoSplitterWebsite(url) => {
                self.auto_splitter_edit().open_auto_splitter_website(&url);
                Update::redraw()
            }
            AutoSplitterCommand::DownloadAutoSplitter => {
                self.auto_splitter_edit().download_auto_splitter();
                Update::redraw()
            }
            AutoSplitterCommand::CancelAutoSplitterDownload => {
                self.auto_splitter_edit().cancel_auto_splitter_download();
                Update::redraw()
            }
            AutoSplitterCommand::ChooseAutoSplitterSettingFile(key) => {
                match self
                    .auto_splitter
                    .auto_splitter_settings
                    .auto_splitter_setting_file_chooser(&key, self.language.get())
                {
                    Some(chooser) => Update::with_message(SplitsEditorWindowCommand::ChooseFile(
                        chooser,
                        SplitsEditorFile::AutoSplitterSetting(key),
                    )),
                    None => Update::none(),
                }
            }
            AutoSplitterCommand::SetSection(command) => Update::redraw_if(
                self.auto_splitter_edit()
                    .set_section_enabled(&command.heading, command.enabled),
            ),
            AutoSplitterCommand::ResetAutoSplitterSettings => Update::redraw_if(
                self.auto_splitter_edit()
                    .reset_active_auto_splitter_settings(),
            ),
        }
    }

    fn handle_comparisons_command(
        &mut self,
        action: ComparisonsCommand,
    ) -> Update<SplitsEditorWindowCommand> {
        match action {
            ComparisonsCommand::MoveComparison(source_index, target_index) => {
                if self
                    .editor
                    .move_comparison(source_index, target_index)
                    .is_ok()
                {
                    self.segments.forget_unfinished();
                    self.rebuild_root();
                    Update::redraw()
                } else {
                    Update::none()
                }
            }
            ComparisonsCommand::OpenComparisonsMenu | ComparisonsCommand::OpenCleaningMenu => {
                Update::none()
            }
        }
    }

    fn handle_variables_command(
        &mut self,
        action: VariablesCommand,
    ) -> Update<SplitsEditorWindowCommand> {
        match action {
            VariablesCommand::OpenAddVariablePrompt => {
                Update::redraw_with(SplitsEditorWindowCommand::OpenPromptDialog(
                    PromptDialogConfig::Text(custom_variable_prompt_config(self.language.get())),
                ))
            }
            VariablesCommand::RemoveCustomVariable(name) => {
                self.editor.remove_custom_variable(&name);
                self.rebuild_root();
                Update::redraw()
            }
        }
    }
}

#[cfg(test)]
mod tests;
