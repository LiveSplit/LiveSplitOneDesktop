//! Run-editor content, widget state and its explicit runtime dependencies.
//!
//! The application owns persistence and native-window lifecycle and supplies the
//! live native theme and read-only language/appearance readers. Callbacks and child
//! modules stay on the UI thread; editor mutations and background auto-splitter adoption
//! happen in a fixed order.
//! The shell and its fields share one appearance. On a preference change the
//! window updates their styles while keeping the active tab and editing models.

pub mod shell;

use crate::{
    integrations::auto_splitter_catalog::{CatalogService, PreparationGate},
    localization::{Label, LanguageHandle, resolve},
    storage::config::SharedConfig,
    timer::{
        auto_splitter::draft::AcceptedAutoSplitter,
        commands::{AttemptStartGuard, MainWindowCommandSink, SplitsEditSession},
    },
    ui::{
        commands::SplitsEditorWindowCommand,
        editor_controls::{EditorControls, images::decode_cached_icon},
        windows::editors::splits::{
            auto_splitter::{
                AutoSplitterEdit, AutoSplitterEditor, build_auto_splitter_editor_content,
            },
            comparisons::{
                ComparisonsEditor, build_cleaning_menu_entries, build_comparisons_menu_entries,
            },
            metadata::{
                MetadataEditor, MetadataInputHandles, build_game_icon_menu_entries,
                build_splits_editor_metadata_section,
            },
            segments::{
                SegmentsEdit, SegmentsEditor,
                table::{SegmentsTableHandles, build_segments_table},
            },
            shell::{
                action::SplitsEditorTab,
                layout::{EditorShell, build_active_side_panel},
            },
            variables::{VariablesEditor, VariablesTable},
        },
    },
};
use livesplit_core::{
    RunEditor, auto_splitting, run::editor::State as RunEditorState, settings::ImageCache,
};
use livesplit_gui::{theme::AppearanceHandle, widgets::Update};
use std::{mem, sync::Arc, time::Duration};

mod auto_splitter;
mod comparisons;
mod controller;
pub use controller::SplitsEditorFile;
mod icon_menu;
mod metadata;
mod segments;
mod speedrun_com;
mod variables;

/// The editor reads its own application's language and appearance when
/// constructing or restyling its controls. Neither reader retains the application.
pub struct SplitsEditorWindowUiInputs {
    pub language: LanguageHandle,
    pub appearance: AppearanceHandle,
    pub controls: EditorControls,
}

pub struct SplitsEditorWindow {
    controls: EditorControls,
    auto_splitter: AutoSplitterEditor,
    language: LanguageHandle,
    shell: EditorShell,
    editor: RunEditor,
    _attempt_start_guard: AttemptStartGuard,
    image_cache: ImageCache,
    segments: SegmentsEditor,
    variables: VariablesEditor,
    variables_table: Option<VariablesTable>,
    metadata: MetadataEditor,
    speedrun_com: crate::integrations::speedrun_com::Integration,
    site_metadata_drafts: crate::integrations::speedrun_com::metadata::Drafts,
    speedrun_fields: speedrun_com::Fields,
    speedrun_presentation: speedrun_com::Presentation,
    speedrun_rules: speedrun_com::rules::View,
    comparisons: ComparisonsEditor,
    config: SharedConfig,
    // Read-only derived paint state; declared last so it drops last.
    // The reader retains no application and schedules neither callbacks nor frames.
    appearance: AppearanceHandle,
}

const AUTO_SPLITTER_PATH_EDIT_DEBOUNCE: Duration = Duration::from_millis(350);

impl SplitsEditorWindow {
    /// Open with the application's live language and appearance. Reader clones in
    /// persistent controls cannot retain or mutate the application itself.
    pub fn new(
        session: SplitsEditSession,
        active_auto_splitting_runtime: Arc<auto_splitting::Runtime<MainWindowCommandSink>>,
        config: SharedConfig,
        preparation: PreparationGate,
        ui: SplitsEditorWindowUiInputs,
    ) -> Self {
        let SplitsEditorWindowUiInputs {
            language,
            appearance,
            controls,
        } = ui;
        let editor =
            RunEditor::new(session.run).expect("current run should open in the run editor");
        let mut image_cache = ImageCache::new();
        let lang = language.get();
        let initial_state = editor.state(&mut image_cache, lang);
        let active_tab = SplitsEditorTab::from_timing_method(initial_state.timing_method);

        let metadata = MetadataEditor::new(&initial_state, &image_cache, lang, appearance.get());
        let segments = SegmentsEditor::new(&initial_state, &appearance);
        let variables = VariablesEditor::new(&initial_state, appearance.get());
        let comparisons = ComparisonsEditor::new(lang);
        let auto_splitter = AutoSplitterEditor::new(
            active_auto_splitting_runtime,
            preparation,
            language.clone(),
            appearance.clone(),
            controls.clone(),
        );
        let shell = EditorShell::new(
            active_tab,
            auto_splitter.catalog.confirm_enabled.clone(),
            &language,
            appearance.get(),
        );

        let mut window = Self {
            controls,
            language,
            editor,
            _attempt_start_guard: session.guard,
            image_cache,
            config,
            appearance,
            speedrun_com: crate::integrations::speedrun_com::Integration::default(),
            site_metadata_drafts: crate::integrations::speedrun_com::metadata::Drafts::default(),
            speedrun_fields: speedrun_com::Fields::default(),
            speedrun_presentation: speedrun_com::Presentation::default(),
            speedrun_rules: speedrun_com::rules::View::default(),
            metadata,
            variables,
            variables_table: None,
            segments,
            auto_splitter,
            comparisons,
            shell,
        };

        // Initial synchronization is followed by a complete panel/root rebuild.
        let _ = window
            .auto_splitter_edit()
            .sync_auto_splitter_settings_from_runtime();
        window
            .auto_splitter_edit()
            .refresh_auto_splitter_settings_panel();
        let enabled = window.config.read(|config| config.speedrun_com_enabled());
        window
            .speedrun_com
            .configure(enabled, window.editor.run().game_name());
        window.rebuild_root();
        window
    }

    // Only the segment component and its core dependencies enter this borrow;
    // the session cannot reach shell state or another feature's retained models.
    fn segments_edit(&mut self) -> SegmentsEdit<'_> {
        self.segments.edit(
            &mut self.editor,
            &mut self.image_cache,
            &self.language,
            &self.appearance,
        )
    }

    fn auto_splitter_edit(&mut self) -> AutoSplitterEdit<'_> {
        self.auto_splitter.edit(&mut self.editor)
    }

    pub fn enable_background(
        &mut self,
        executor: livesplit_gui::BackgroundExecutor,
        sink: MainWindowCommandSink,
        service: CatalogService,
    ) {
        let game = self.metadata.game_name.text();
        let enabled = self.config.read(|config| config.speedrun_com_enabled());
        self.speedrun_com
            .enable_background(executor.clone(), enabled, &game);
        self.speedrun_rules.enable_background(executor.clone());
        self.refresh_speedrun_com();
        let state = self.editor_state();
        self.rebuild_content(&state);
        self.auto_splitter_edit()
            .enable_background(executor, sink, service, game);
    }

    pub fn take_background_result(&mut self) -> bool {
        self.auto_splitter_edit().take_background_result()
    }

    /// Publish edits only once the timer has accepted the replacement run.
    pub fn commit_auto_splitter(&mut self) -> AcceptedAutoSplitter {
        mem::take(&mut self.auto_splitter.module).commit()
    }

    fn resolve(&self, label: Label) -> &'static str {
        resolve(label, self.language.get())
    }

    fn rebuild_root(&mut self) {
        let state = self.editor_state();
        self.metadata.sync_metadata_inputs_from_editor(&state);
        self.refresh_tab_content(&state);
    }

    fn refresh_tab_content(&mut self, state: &RunEditorState) {
        self.segments_edit().sync_segment_inputs_from_editor(state);
        self.variables
            .sync_variable_inputs_from_editor(state, self.appearance.get());
        self.segments_edit().sync_selection_state_from_editor(state);
        self.rebuild_content(state);
    }

    // Language/theme changes only replace widget chrome. Keep that operation
    // separate from syncing editor values, which can overwrite a field's draft
    // text before the user commits it.
    fn rebuild_content(&mut self, state: &RunEditorState) {
        self.sync_speedrun_presentation();
        self.variables_table = None;
        let game_icon = decode_cached_icon(&self.image_cache, &state.icon);
        // The caller rebuilds the root, so this selection flag adds no invalidation.
        let _ = self
            .shell
            .timing_tabs
            .set_selected(self.shell.active_tab.index(self.speedrun_com.enabled()));
        self.sync_action_panel();

        match self.shell.active_tab {
            SplitsEditorTab::RealTime | SplitsEditorTab::GameTime => {
                // Both explicit navigation and removal of the Rules tab can
                // reveal this grid. Restore after synchronizing its cells.
                self.segments
                    .restore_unfinished(self.editor.selected_timing_method());
                self.shell.editor_panel.set_child(build_segments_table(
                    state,
                    &self.image_cache,
                    &self.segments.segment_rows,
                    &self.segments.group_names,
                    SegmentsTableHandles {
                        controls: self.controls.clone(),
                        selected_segment: self.segments.selected_segment.clone(),
                        segment_icon_menu: self.segments.segment_icon_menu.clone(),
                        comparison_header_menu: self.comparisons.comparison_header_menu.clone(),
                        comparison_header_menu_source: self
                            .comparisons
                            .comparison_header_menu_source
                            .clone(),
                        comparison_header_menu_name: self
                            .comparisons
                            .comparison_header_menu_name
                            .clone(),
                    },
                    self.language.clone(),
                    self.appearance.clone(),
                ));
            }
            SplitsEditorTab::Variables => {
                let (table, panel) = VariablesTable::mount(
                    &self.variables.variable_rows,
                    &self.speedrun_fields,
                    &self.language,
                    &self.appearance,
                    &self.controls,
                );
                self.shell.editor_panel.set_child(panel);
                self.variables_table = Some(table);
            }
            SplitsEditorTab::AutoSplitter => {
                self.shell
                    .editor_panel
                    .set_child(build_auto_splitter_editor_content(
                        self.auto_splitter
                            .auto_splitter_settings
                            .settings_panel
                            .clone(),
                        &self.auto_splitter.catalog,
                        self.appearance.get(),
                    ));
            }
            SplitsEditorTab::Rules => {
                let content = self.rules_content();
                self.shell.editor_panel.set_child(content);
            }
        }

        // Popup configuration is replaced during root synchronization, before opening.
        let _ = self
            .metadata
            .game_icon_menu
            .set_entries(build_game_icon_menu_entries(
                game_icon.is_some(),
                self.language.get(),
            ));
        let _ = self
            .comparisons
            .comparisons_menu
            .set_entries(build_comparisons_menu_entries(self.language.get()));
        let _ = self
            .comparisons
            .cleaning_menu
            .set_entries(build_cleaning_menu_entries(self.language.get()));

        self.shell
            .metadata_panel
            .set_child(build_splits_editor_metadata_section(
                game_icon,
                self.metadata.game_icon_menu.clone(),
                self.metadata.game_icon_menu_source.clone(),
                MetadataInputHandles {
                    game_name: self.metadata.game_name.clone(),
                    category_name: self.metadata.category_name.clone(),
                    offset: self.metadata.offset.clone(),
                    attempts: self.metadata.attempts.clone(),
                },
                self.language.clone(),
                self.appearance.get(),
                &self.controls,
            ));
    }

    fn sync_action_panel(&mut self) {
        let next_side_panel = self.shell.active_tab.side_panel_kind();

        if self.shell.active_side_panel == Some(next_side_panel) {
            return;
        }

        // Reuse unchanged controls to preserve keyboard focus and avoid widget
        // allocations during ordinary edits. Pointer correctness is handled by
        // the GUI's post-layout refresh, including when this rail is replaced.
        self.shell.action_panel.set_child(build_active_side_panel(
            next_side_panel,
            self.segments.action_buttons.clone(),
            (
                self.comparisons.comparisons_menu.clone(),
                self.comparisons.comparisons_menu_source.clone(),
            ),
            (
                self.comparisons.cleaning_menu.clone(),
                self.comparisons.cleaning_menu_source.clone(),
            ),
            self.auto_splitter.catalog.actions.clone(),
            &self.language,
            self.appearance.get(),
            &self.controls.popups,
        ));

        self.shell.active_side_panel = Some(next_side_panel);
    }
}

// Mirrors editor values, selection and validation into retained widget models.
//
// Workflows and persistence belong to the controller. Callers keep synchronization
// on the UI thread and respect the replacement guards: unchanged model
// identity retains captured chrome, drafts and editing history.

// This module owns the "mirror the editor and the widgets back onto each
// other" part of the splits editor. Keeping those synchronization rules
// together makes the remaining shell easier to read and also reduces the risk
// of future regressions where one input path updates a field but forgets to
// refresh the corresponding widget or validation state.

impl SplitsEditorWindow {
    pub fn editor_state(&mut self) -> RunEditorState {
        self.editor
            .state(&mut self.image_cache, self.language.get())
    }

    pub fn show_auto_splitter(&mut self) {
        self.shell
            .timing_tabs
            .set_selected(SplitsEditorTab::AutoSplitter.index(self.speedrun_com.enabled()));
        self.apply_non_action_update(Update::none());
    }

    fn apply_variable_inputs(&mut self) -> bool {
        let custom_changed = self
            .variables
            .sync_editor_from_variable_inputs(&mut self.editor);
        let site_changed = self.speedrun_fields.apply(&mut self.editor);
        custom_changed || site_changed
    }

    /// Flush the mounted fields before a command can read or rebuild them.
    /// Inactive tabs retain their models and cannot supply new user input.
    fn commit_tab_inputs(&mut self) {
        match self.shell.active_tab {
            SplitsEditorTab::RealTime | SplitsEditorTab::GameTime => {
                self.segments_edit().commit_segment_drafts()
            }
            SplitsEditorTab::Variables => {
                self.apply_variable_inputs();
            }
            SplitsEditorTab::Rules | SplitsEditorTab::AutoSplitter => {}
        }
    }

    /// Both direct tab selection and history leave through this boundary.
    /// Submit visible cells while their indices and timing method still name
    /// the old values. The session's Apply and Cancel remain explicit actions.
    fn activate_tab(&mut self, next_tab: SplitsEditorTab) {
        if let Some(method) = self.shell.active_tab.timing_method() {
            self.segments
                .capture_unfinished(method, self.language.get());
        }
        self.commit_tab_inputs();
        self.shell.active_tab = next_tab;
        if let Some(method) = next_tab.timing_method()
            && method != self.editor.selected_timing_method()
        {
            self.editor.select_timing_method(method);
        }

        if next_tab == SplitsEditorTab::AutoSplitter {
            let runtime_sync = self
                .auto_splitter_edit()
                .sync_auto_splitter_settings_from_runtime();
            if runtime_sync.structure_changed {
                self.auto_splitter_edit()
                    .refresh_auto_splitter_settings_panel();
            }
        }

        // Metadata stays visible across tabs. Resyncing its inputs here
        // would replace an in-progress offset or attempt-count edit.
        let state = self.editor_state();
        self.refresh_tab_content(&state);
    }

    pub fn apply_non_action_update(
        &mut self,
        update: Update<SplitsEditorWindowCommand>,
    ) -> Update<SplitsEditorWindowCommand> {
        let next = SplitsEditorTab::from_index(
            self.shell.timing_tabs.selected(),
            self.speedrun_com.enabled(),
        );
        if next != self.shell.active_tab {
            self.shell.history.visit(self.shell.active_tab);
            self.activate_tab(next);
            return Update {
                needs_redraw: true,
                ..update
            };
        }

        // Names and numeric metadata are available directly from core. Taking
        // an editor snapshot here would format every segment and comparison
        // even for an input event that did not change a metadata field.
        let site_metadata_changed = self.metadata.game_name.with_field_mut(|game| {
            self.metadata.category_name.with_field_mut(|category| {
                let game = game.input.text();
                let category = category.input.text();
                let game_changed = game != self.editor.game_name();
                let category_changed = category != self.editor.category_name();
                if !game_changed && !category_changed {
                    return false;
                }

                // Site choices are keyed by the old names. Capture them
                // before either setter invalidates the run's association.
                if self.speedrun_com.enabled() {
                    self.site_metadata_drafts.prepare(
                        &mut self.editor,
                        game,
                        category,
                        self.speedrun_com.info(),
                    );
                }
                if game_changed {
                    self.editor.set_game_name(game);
                }
                if category_changed {
                    self.editor.set_category_name(category);
                }
                true
            })
        });

        let numeric_metadata_changed = self
            .metadata
            .sync_numeric_inputs(&mut self.editor, self.language.get());

        if site_metadata_changed {
            self.refresh_speedrun_com();
        }

        // A field's warning sign asks for the retry through its chrome, which
        // only records it; the integration lives here. Take both requests.
        let retry_requested = [&self.metadata.game_name, &self.metadata.category_name]
            .map(|field| field.with_field_mut(|field| mem::take(&mut field.data.retry_requested)))
            .contains(&true);

        if retry_requested {
            self.retry_speedrun_com();
        }

        let catalog_changed = self.auto_splitter_edit().sync_catalog_controls();
        let auto_splitter_selection_changed =
            self.auto_splitter_edit().sync_auto_splitter_selected_path();

        if auto_splitter_selection_changed {
            self.auto_splitter_edit()
                .refresh_auto_splitter_settings_panel();
        }

        let auto_splitter_settings_changed = self
            .auto_splitter_edit()
            .sync_auto_splitter_settings_from_controls();

        let (segment_validation_changed, segment_changed, variable_changed) =
            match self.shell.active_tab {
                SplitsEditorTab::RealTime | SplitsEditorTab::GameTime => (
                    self.segments_edit().sync_segment_input_validation(),
                    self.segments_edit().sync_editor_from_segment_inputs(),
                    false,
                ),
                SplitsEditorTab::Variables => (false, false, self.apply_variable_inputs()),
                SplitsEditorTab::AutoSplitter | SplitsEditorTab::Rules => (false, false, false),
            };

        if site_metadata_changed {
            self.refresh_speedrun_content();
        }

        Update {
            needs_redraw: update.needs_redraw
                || catalog_changed
                || segment_validation_changed
                || site_metadata_changed
                || numeric_metadata_changed
                || segment_changed
                || variable_changed
                || retry_requested
                || auto_splitter_selection_changed
                || auto_splitter_settings_changed,
            ..update
        }
    }
}
