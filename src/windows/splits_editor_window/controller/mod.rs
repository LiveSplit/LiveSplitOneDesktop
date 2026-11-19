//! Run-editor actions, popup results, dialog bridging and WindowWidget callbacks.
//!
//! Synchronization with editor state belongs to the sibling sync module. Callers
//! dispatch on the UI thread and supply the live native theme; controller actions
//! return owned dialog commands in the same call as their operation result.

mod preferences;

use crate::{
    config::Config,
    file_dialog,
    localization::Label,
    window_commands::{MessageDialogKind, SplitsEditorWindowCommand},
    windows::{
        SPLITS_EDITOR_WINDOW_KEY, TextPromptDialogConfig, TextPromptSubmit, WindowContent,
        WindowWidget, main_window_icon,
        splits_editor_window::{
            SplitsEditorWindow,
            action::{SplitsEditorCommand, SplitsEditorTab},
            auto_splitter::AutoSplitterCommand,
            comparisons::{
                CleaningMenuAction, ComparisonHeaderMenuAction, ComparisonsCommand,
                ComparisonsEditor, ComparisonsMenuAction, comparison_name_prompt_config,
            },
            layout::{SPLITS_EDITOR_MIN_HEIGHT, SPLITS_EDITOR_MIN_WIDTH, splits_editor_root},
            metadata::GameIconMenuAction,
            segments::{EditorRowTarget, SegmentCommand, SegmentIconMenuAction},
            variables::{VariablesCommand, custom_variable_prompt_config},
        },
    },
};
use livesplit_core::{
    Run,
    run::editor::{SelectionState, cleaning::CleanUp as SumOfBestCleanUp},
    settings::Image as RunImage,
};
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, EditingContext, FontContext, FrameRequest,
    GuiResult, NativeSwitches, NativeTextBodies, PopupResult, WindowDefinition, WindowTheme,
    accesskit::ActionRequest,
    command_modifier_active, diagnostics,
    dpi::LogicalSize,
    graphics::{Canvas, Rect},
    input::{CursorIcon, ElementState, MouseButton},
    widgets::{Event, RenderState, Update, Widget},
};

use std::path::PathBuf;

// This module owns the imperative controller side of the splits editor:
// commands, popup/menu handling, dialog bridging, and event dispatch. That is
// distinct from the synchronization rules in `sync.rs`, so separating the two
// keeps future edits from mixing "what action happened" with "how do we mirror
// the resulting state across widgets and the editor".

#[derive(Clone, Copy)]
enum IconTarget {
    Game,
    Row(EditorRowTarget),
}

/// A menu command owned by the editor. Other popup results belong to the
/// widget that opened them, including text-field editing commands.
enum MenuAction {
    GameIcon(GameIconMenuAction),
    SegmentIcon(SegmentIconMenuAction, EditorRowTarget),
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
        } else if let Some((action, target)) = self.segments.icon_action(result) {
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
        self.segments_edit().commit_segment_drafts();

        Some(match action {
            MenuAction::GameIcon(action) => match action {
                GameIconMenuAction::SetIcon => self.choose_game_icon(),
                GameIconMenuAction::RemoveIcon => {
                    self.editor.remove_game_icon();
                    self.rebuild_root();
                    Update::redraw()
                }
            },
            MenuAction::SegmentIcon(action, row_index) => match action {
                SegmentIconMenuAction::SetIcon => self.choose_segment_icon(row_index),
                SegmentIconMenuAction::RemoveIcon => {
                    self.remove_segment_icon(row_index);
                    Update::redraw()
                }
            },
            MenuAction::Comparisons(action) => match action {
                ComparisonsMenuAction::Add => {
                    Update::redraw_with(SplitsEditorWindowCommand::OpenTextPromptDialog {
                        config: comparison_name_prompt_config(
                            Label::AddComparison,
                            Label::AddComparisonPrompt,
                            Label::Add,
                            TextPromptSubmit::Add,
                            String::new(),
                            self.language.get(),
                        ),
                    })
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
                ComparisonsMenuAction::GenerateGoal => {
                    Update::redraw_with(SplitsEditorWindowCommand::OpenTextPromptDialog {
                        config: TextPromptDialogConfig {
                            title: self.resolve(Label::GenerateGoalComparison).to_owned(),
                            description: self
                                .resolve(Label::GenerateGoalComparisonPrompt)
                                .to_owned(),
                            label: self.resolve(Label::Time).to_owned(),
                            placeholder: "0:00".to_owned(),
                            default_value: String::new(),
                            confirm_label: self.resolve(Label::Generate).to_owned(),
                            submit: TextPromptSubmit::GenerateGoal,
                        },
                    })
                }
                ComparisonsMenuAction::Copy => {
                    Update::redraw_with(SplitsEditorWindowCommand::OpenTextPromptDialog {
                        config: comparison_name_prompt_config(
                            Label::CopyComparison,
                            Label::CopyComparisonPrompt,
                            Label::CopyAction,
                            TextPromptSubmit::Copy,
                            String::new(),
                            self.language.get(),
                        ),
                    })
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
                ComparisonHeaderMenuAction::Rename => {
                    Update::redraw_with(SplitsEditorWindowCommand::OpenTextPromptDialog {
                        config: TextPromptDialogConfig {
                            title: self.resolve(Label::RenameComparison).to_owned(),
                            description: format!(
                                "{} {comparison_name}",
                                self.resolve(Label::Current)
                            ),
                            label: self.resolve(Label::NewName).to_owned(),
                            placeholder: self.resolve(Label::ComparisonName).to_owned(),
                            default_value: comparison_name.clone(),
                            confirm_label: self.resolve(Label::Rename).to_owned(),
                            submit: TextPromptSubmit::RenameComparison {
                                old_name: comparison_name,
                            },
                        },
                    })
                }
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
                self.apply_icon_selection(IconTarget::Game, file_dialog::read_image(&path))
            }
            SplitsEditorFile::SegmentIcon(target) => {
                self.apply_icon_selection(IconTarget::Row(target), file_dialog::read_image(&path))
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
        selection: Result<Vec<u8>, String>,
    ) -> Update<SplitsEditorWindowCommand> {
        // A failed read is an actionable result of this chooser invocation.
        // Return its owned dialog before touching the run or its selection;
        // the application can present it after releasing this borrow.
        let bytes = match selection {
            Ok(bytes) => bytes,
            Err(description) => {
                return Update::redraw_with(SplitsEditorWindowCommand::OpenMessageDialog {
                    title: self.resolve(Label::FailedToOpenImageTitle).to_owned(),
                    description,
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

    fn copy_comparison_name(&mut self, comparison_name: &str) -> Result<(), String> {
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
            TextPromptSubmit::Copy => return self.copy_comparison_name(&text),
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

    fn handle_action(&mut self, action: SplitsEditorCommand) -> Update<SplitsEditorWindowCommand> {
        // Accessibility can edit an unfocused field and activate an action
        // without a pointer event or blur. Gather every visible draft at this
        // command boundary before committing or changing canonical row owners.
        self.segments_edit().commit_segment_drafts();

        match action {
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
            SegmentCommand::ChooseSegmentIcon(index) => self.choose_segment_icon(index),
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
                self.editor.move_segments_up();
                self.rebuild_root();
                Update::redraw()
            }
            SegmentCommand::MoveSegmentsDown => {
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
            AutoSplitterCommand::AutoSplitterWebsite => {
                self.auto_splitter_edit().open_auto_splitter_website();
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
                Update::redraw_with(SplitsEditorWindowCommand::OpenTextPromptDialog {
                    config: custom_variable_prompt_config(self.language.get()),
                })
            }
            VariablesCommand::RemoveCustomVariable(name) => {
                self.editor.remove_custom_variable(&name);
                self.rebuild_root();
                Update::redraw()
            }
        }
    }
}

impl WindowContent for SplitsEditorWindow {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        WindowDefinition::new(
            SPLITS_EDITOR_WINDOW_KEY,
            self.resolve(Label::SplitsEditorTitle),
        )
        .icon(main_window_icon())
        .resizable(true)
        .surface_size(LogicalSize::new(800.0, f64::from(SPLITS_EDITOR_MIN_HEIGHT)))
        .min_surface_size(LogicalSize::new(
            f64::from(SPLITS_EDITOR_MIN_WIDTH),
            f64::from(SPLITS_EDITOR_MIN_HEIGHT),
        ))
        .theme(theme)
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        self.shell
            .root
            .layout(fonts, Rect::from_xywh(0.0, 0.0, width, height))?;
        let mut builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        let mut path = Vec::new();
        let mut nodes = Vec::new();
        self.shell
            .root
            .append_accessibility(&mut builder, &mut path, &mut nodes);
        Ok(builder.finish(nodes))
    }
}

impl livesplit_gui::WindowPresentation for SplitsEditorWindow {
    fn frame_request(&self) -> FrameRequest {
        let auto_splitter_poll = self
            .auto_splitter
            .should_poll_auto_splitter_settings(
                self.shell.active_tab == SplitsEditorTab::AutoSplitter,
            )
            .then_some(self.auto_splitter.next_auto_splitter_settings_poll_at);
        [
            self.shell.root.frame_request(),
            FrameRequest::deadline(auto_splitter_poll),
            FrameRequest::deadline(self.auto_splitter.auto_splitter_path_edit_deadline),
        ]
        .into_iter()
        .fold(FrameRequest::default(), FrameRequest::merge)
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.shell
            .root
            .render(canvas, fonts, width, height, render_state)
            .map(|()| None)
    }

    fn present_native_switches(&mut self, switches: NativeSwitches<'_>) {
        // Presentation only collects painted toggle tracks; toggles return no
        // update for it, and no settings synchronization may run per paint.
        let _ = self.shell.root.handle_event(switches.event());
    }

    fn present_native_text(&mut self, bodies: NativeTextBodies<'_>) {
        // Presentation only collects painted text field bodies; fields return
        // no update for it, and no synchronization may run per paint.
        let _ = self.shell.root.handle_event(bodies.event());
    }

    fn ime_allowed(&self) -> bool {
        self.shell.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.shell.root.ime_cursor_area()
    }

    fn editing(&self) -> Option<EditingContext> {
        self.shell.root.editing()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.shell.root.cursor_icon()
    }

    fn theme_changed(&mut self) {
        // Rebuild the shell around the same slots and tab/confirmation
        // handles. The controller and pending edits outlive this paint change.
        self.shell.root.replace_preserving_focus(splits_editor_root(
            self.shell.action_panel.clone(),
            self.shell.editor_panel.clone(),
            self.shell.metadata_panel.clone(),
            self.shell.timing_tabs.clone(),
            self.auto_splitter.catalog.confirm_enabled.clone(),
            &self.language,
            self.appearance.get(),
        ));
        self.refresh_input_styles();
        self.refresh_speedrun_com();
        self.auto_splitter.catalog.local_controls_initialized = false;
        self.auto_splitter.catalog.actions_state = None;
        {
            let lang = self.language.get();
            self.auto_splitter_edit().refresh_catalog(lang)
        };

        // The app invokes this hook for language changes as well. Rebuilding
        // widgets alone leaves strings cached in shared handles in the old
        // language. Refresh only their chrome, preserving edits and selection.
        self.sync_speedrun_tabs();

        for (handle, label, placeholder) in [
            (&self.metadata.game_name, Label::Game, Some(Label::GameName)),
            (
                &self.metadata.category_name,
                Label::Category,
                Some(Label::CategoryName),
            ),
            (&self.metadata.offset, Label::StartTimerAt, None),
            (&self.metadata.attempts, Label::Attempts, None),
        ] {
            handle.with_field_mut(|field| {
                field.data.label = self.resolve(label);

                if let Some(placeholder) = placeholder {
                    field.data.placeholder = self.resolve(placeholder);
                }
            });
        }

        self.auto_splitter
            .auto_splitter_path
            .with_field_mut(|field| {
                field.data.placeholder =
                    self.resolve(Label::AutoSplitterPathPlaceholder).to_owned();
            });

        self.auto_splitter_edit()
            .refresh_auto_splitter_settings_panel();
        // Theme changes really do need fresh button widgets because their
        // cached styles are theme-derived. Resetting the remembered panel kind
        // here refreshes the chrome while normal edits can reuse the controls.
        self.shell.active_side_panel = None;
        let state = self.editor_state();
        self.rebuild_content(&state);
    }
}

impl WindowWidget for SplitsEditorWindow {
    type Command = SplitsEditorWindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorWindowCommand> {
        if let Event::PopupResult(result) = &event
            && let Some(update) = self.apply_popup_result(result)
        {
            return update;
        }

        let frame_now = match &event {
            Event::Frame { now, .. } => Some(*now),
            _ => None,
        };

        if let Event::ModifiersChanged(modifiers) = &event {
            self.shell.modifiers = *modifiers;
        }

        let should_sync_editor = matches!(
            &event,
            Event::PopupResult(_)
                | Event::MouseInput { .. }
                | Event::KeyboardInput(_)
                | Event::Edit { .. }
                | Event::Ime(_)
                | Event::Focused(_)
                | Event::WindowFocused(_)
                | Event::NativeSwitchActivated(_)
                | Event::NativeText(_)
        );

        if matches!(
            event,
            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            }
        ) {
            // Commit even when clicking the same cell or Ctrl-clicking another
            // row without moving focus. Do not wait for blur after selection:
            // core's active-segment APIs would then target the newly clicked row.
            self.segments_edit().commit_segment_drafts();
            let preserve_focus = command_modifier_active(self.shell.modifiers)
                && self
                    .segments
                    .hovered_segment_row
                    .get()
                    .is_some_and(|target| match target {
                        EditorRowTarget::Segment(index) => {
                            self.segments.selected_segment.selection_state(index)
                                == SelectionState::Selected
                        }
                        EditorRowTarget::Group(index) => {
                            self.segments.selected_segment.is_group_selected(index)
                        }
                    });

            if !preserve_focus {
                // Clear before click dispatch; the clicked control supplies the event update.
                let _ = self.shell.root.clear_focus();
            }
        }

        let update = self.shell.root.handle_event(event);

        if let Some(action) = update.message {
            return self.handle_action(action.command);
        }

        if let Some(now) = frame_now {
            let auto_splitter_visible = self.shell.active_tab == SplitsEditorTab::AutoSplitter;
            let due = self.auto_splitter_edit().take_due_auto_splitter_path(now);
            let preparing = due.is_some();
            if let Some(path) = due {
                self.auto_splitter_edit().prepare_auto_splitter_path(path);
            }

            let settings_changed = self
                .auto_splitter_edit()
                .poll_auto_splitter_settings(now, auto_splitter_visible);
            return Update {
                needs_redraw: update.needs_redraw || preparing || settings_changed,
                message: None,
                scroll_request: update.scroll_request,
            };
        }

        if !should_sync_editor {
            return Update {
                needs_redraw: update.needs_redraw,
                message: None,
                scroll_request: update.scroll_request,
            };
        }

        self.apply_non_action_update(Update {
            needs_redraw: update.needs_redraw,
            message: None,
            scroll_request: update.scroll_request,
        })
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<SplitsEditorWindowCommand> {
        let update = self.shell.root.handle_accessibility_action(path, request);

        if let Some(action) = update.message {
            return self.handle_action(action.command);
        }

        self.apply_non_action_update(Update {
            needs_redraw: update.needs_redraw,
            message: None,
            scroll_request: update.scroll_request,
        })
    }
}

#[cfg(test)]
mod tests;
