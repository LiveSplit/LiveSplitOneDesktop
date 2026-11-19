//! Run-editor content, widget state and its explicit runtime dependencies.
//!
//! The application owns persistence and native-window lifecycle and supplies the
//! live native theme and read-only language/appearance readers. Callbacks and child
//! modules stay on the UI thread; editor mutations and background auto-splitter adoption
//! happen in a fixed order.
//! The shell and its fields share one appearance. On a preference change the
//! window updates their styles while keeping the active tab and editing models.

use crate::{
    auto_splitter_catalog::{CatalogService, PreparationGate},
    config::SharedConfig,
    localization::{Label, LanguageHandle, resolve},
    timer_command_sink::{AttemptStartGuard, MainWindowCommandSink, SplitsEditSession},
    window_commands::SplitsEditorWindowCommand,
    windows::{
        EditorControls,
        splits_editor_window::{
            action::SplitsEditorTab,
            auto_splitter::{
                AutoSplitterEdit, AutoSplitterEditor, AutoSplitterSettingsEditor, ModuleDraft,
                auto_splitter_compact_text_input_handle, build_auto_splitter_editor_content,
                catalog,
            },
            comparisons::{
                ComparisonsEditor, build_cleaning_menu_entries, build_comparisons_menu_entries,
            },
            layout::{EditorShell, build_active_side_panel, splits_editor_root},
            metadata::{
                MetadataEditor, MetadataInputHandles, build_game_icon_menu_entries,
                build_splits_editor_metadata_section, metadata_text_input_handle,
            },
            segments::{
                HoveredSegmentRowHandle, SegmentActionHandles, SegmentsEdit, SegmentsEditor,
                SelectedSegmentHandle, segment_row_input_handles_from_values,
            },
            segments_table::{SegmentsTableHandles, build_segments_table},
            util::{
                RunEditorStateExt, decode_cached_icon, default_category_suggestions,
                permanent_custom_variables, set_metadata_input_suggestions,
            },
            variables::{
                VariablesEditor, build_variables_editor_content,
                variable_row_input_handles_from_values,
            },
        },
    },
};
use livesplit_core::{
    RunEditor, auto_splitting, run::editor::State as RunEditorState, settings::ImageCache,
};
use livesplit_gui::{
    PopupSourceId, RichClipboard,
    input::ModifiersState,
    text_input::TextInputContent,
    theme::AppearanceHandle,
    widgets::{
        Column, PopupMenuEntry, PopupMenuHandle, SegmentedControlHandle, Slot, SlotHandle,
        SuggestionOrder, Update,
    },
};
use std::{
    cell::RefCell,
    mem,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

mod action;
mod auto_splitter;
pub use auto_splitter::{AcceptedAutoSplitter, AutoSplitterWindow};
mod comparisons;
mod controller;
pub use controller::SplitsEditorFile;
mod layout;
mod metadata;
#[cfg(test)]
mod presentation_tests;
mod segments;
mod segments_table;
mod speedrun_com;
mod style;
mod util;
mod variables;

/// The editor reads its own application's language and appearance when
/// constructing or restyling its controls. Neither reader retains the application.
pub struct SplitsEditorWindowUiInputs {
    pub clipboard: RichClipboard,
    pub language: LanguageHandle,
    pub appearance: AppearanceHandle,
    pub controls: EditorControls,
}

pub struct SplitsEditorWindow {
    clipboard: RichClipboard,
    controls: EditorControls,
    auto_splitter: AutoSplitterEditor,
    language: LanguageHandle,
    shell: EditorShell,
    editor: RunEditor,
    _attempt_start_guard: AttemptStartGuard,
    image_cache: ImageCache,
    segments: SegmentsEditor,
    variables: VariablesEditor,
    metadata: MetadataEditor,
    speedrun_com: crate::speedrun_com::Integration,
    site_metadata_drafts: crate::speedrun_com::metadata::Drafts,
    speedrun_fields: speedrun_com::Fields,
    speedrun_presentation: speedrun_com::Presentation,
    speedrun_rules: speedrun_com::rules::View,
    comparisons: ComparisonsEditor,
    config: SharedConfig,
    // Read-only derived paint state; declared last so it drops last.
    // The reader retains no application and schedules neither callbacks nor frames.
    appearance: AppearanceHandle,
}

const AUTO_SPLITTER_SETTINGS_POLL_INTERVAL: Duration = Duration::from_millis(100);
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
            clipboard,
            language,
            appearance,
            controls,
        } = ui;
        let editor =
            RunEditor::new(session.run).expect("current run should open in the run editor");
        let mut image_cache = ImageCache::new();
        let initial_state = editor.state(&mut image_cache, language.get());
        let active_tab = SplitsEditorTab::from_timing_method(initial_state.timing_method);
        let action_buttons = SegmentActionHandles::new();
        let action_panel = SlotHandle::new(Column::new());
        let editor_panel = SlotHandle::new(Column::new());
        let metadata_panel = SlotHandle::new(Column::new());
        let game_icon_menu = PopupMenuHandle::new(build_game_icon_menu_entries(
            decode_cached_icon(&image_cache, &initial_state.icon).is_some(),
            language.get(),
        ));
        let segment_icon_menu = PopupMenuHandle::new(Vec::<PopupMenuEntry>::new());
        let comparisons_menu = PopupMenuHandle::new(build_comparisons_menu_entries(language.get()));
        let cleaning_menu = PopupMenuHandle::new(build_cleaning_menu_entries(language.get()));
        let comparison_header_menu = PopupMenuHandle::new(Vec::<PopupMenuEntry>::new());

        let timing_tabs = SegmentedControlHandle::new(
            [
                resolve(Label::RealTime, language.get()),
                resolve(Label::GameTime, language.get()),
                resolve(Label::Variables, language.get()),
                resolve(Label::AutoSplitter, language.get()),
            ],
            active_tab.index(false),
        );

        let hovered_segment_row = HoveredSegmentRowHandle::default();

        let selected_segment = SelectedSegmentHandle::new(
            initial_state
                .segments()
                .map(|segment| segment.selected.clone())
                .collect(),
        );

        let segment_rows = initial_state
            .segments()
            .map(|segment| {
                segment_row_input_handles_from_values(
                    segment,
                    selected_segment.clone(),
                    &appearance,
                )
            })
            .collect();
        let variable_rows = permanent_custom_variables(&initial_state)
            .map(|(name, value)| {
                variable_row_input_handles_from_values(name, value, appearance.get())
            })
            .collect();

        let game_name = metadata_text_input_handle(
            resolve(Label::Game, language.get()),
            resolve(Label::GameName, language.get()),
            initial_state.game.clone(),
            TextInputContent::Text,
            appearance.get(),
        );

        let category_name = metadata_text_input_handle(
            resolve(Label::Category, language.get()),
            resolve(Label::CategoryName, language.get()),
            initial_state.category.clone(),
            TextInputContent::Text,
            appearance.get(),
        );

        // Every category stays visible. Query-dependent ranking would move the
        // whole menu whenever another category is selected, so keep it alphabetical.
        category_name.with_field_mut(|field| {
            field.data.suggestion_order = SuggestionOrder::Alphabetical;
        });
        set_metadata_input_suggestions(&category_name, default_category_suggestions());

        let offset = metadata_text_input_handle(
            resolve(Label::StartTimerAt, language.get()),
            "0:00",
            initial_state.offset.clone(),
            TextInputContent::Number,
            appearance.get(),
        );

        let attempts = metadata_text_input_handle(
            resolve(Label::Attempts, language.get()),
            "0",
            initial_state.attempts.to_string(),
            TextInputContent::Number,
            appearance.get(),
        );

        let auto_splitter_path = active_auto_splitting_runtime.loaded_path();
        let module = if auto_splitter_path.is_some() {
            ModuleDraft::current(active_auto_splitting_runtime)
        } else {
            ModuleDraft::Unloaded
        };
        let initial_auto_splitter_path = auto_splitter_path.clone();

        let auto_splitter_path = auto_splitter_compact_text_input_handle(
            resolve(Label::AutoSplitterPathPlaceholder, language.get()),
            auto_splitter_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            appearance.get(),
        );

        let catalog = catalog::AutoSplitterSelection::new(preparation);

        let root = splits_editor_root(
            action_panel.clone(),
            editor_panel.clone(),
            metadata_panel.clone(),
            timing_tabs.clone(),
            catalog.confirm_enabled.clone(),
            &language,
            appearance.get(),
        );

        let auto_splitter_settings = AutoSplitterSettingsEditor::new(initial_auto_splitter_path);

        let auto_splitter_language = language.clone();
        let auto_splitter_appearance = appearance.clone();
        let auto_splitter_controls = controls.clone();

        let mut window = Self {
            clipboard,
            controls,
            language,
            editor,
            _attempt_start_guard: session.guard,
            image_cache,
            config,
            appearance,
            speedrun_com: crate::speedrun_com::Integration::default(),
            site_metadata_drafts: crate::speedrun_com::metadata::Drafts::default(),
            speedrun_fields: speedrun_com::Fields::default(),
            speedrun_presentation: speedrun_com::Presentation::default(),
            speedrun_rules: speedrun_com::rules::View::default(),
            metadata: MetadataEditor {
                game_icon_menu,
                game_icon_menu_source: PopupSourceId::new(),
                game_name,
                category_name,
                offset,
                attempts,
            },
            variables: VariablesEditor { variable_rows },
            segments: SegmentsEditor {
                hovered_segment_row,
                action_buttons,
                selected_segment,
                segment_rows,
                group_names: Vec::new(),
                segment_icon_menu,
                segment_icon_menu_source: PopupSourceId::new(),
                segment_icon_menu_row: Rc::new(RefCell::new(None)),
            },
            auto_splitter: AutoSplitterEditor {
                catalog,
                auto_splitter_path,
                module,
                auto_splitter_settings,
                next_auto_splitter_settings_poll_at: Instant::now(),
                auto_splitter_path_edit_deadline: None,
                language: auto_splitter_language,
                appearance: auto_splitter_appearance,
                controls: auto_splitter_controls,
            },
            comparisons: ComparisonsEditor {
                comparisons_menu,
                comparisons_menu_source: PopupSourceId::new(),
                cleaning_menu,
                cleaning_menu_source: PopupSourceId::new(),
                comparison_header_menu,
                comparison_header_menu_source: PopupSourceId::new(),
                comparison_header_menu_name: Rc::new(RefCell::new(None)),
            },
            shell: EditorShell {
                root,
                active_tab,
                active_side_panel: None,
                modifiers: ModifiersState::default(),
                action_panel,
                editor_panel,
                metadata_panel,
                timing_tabs,
            },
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
        self.segments_edit().sync_segment_inputs_from_editor(&state);
        self.variables
            .sync_variable_inputs_from_editor(&state, self.appearance.get());
        self.segments_edit()
            .sync_selection_state_from_editor(&state);
        self.rebuild_content(&state);
    }

    // Language/theme changes only replace widget chrome. Keep that operation
    // separate from syncing editor values, which can overwrite a field's draft
    // text before the user commits it.
    fn rebuild_content(&mut self, state: &RunEditorState) {
        self.sync_speedrun_presentation();
        self.sync_speedrun_variables();
        let game_icon = decode_cached_icon(&self.image_cache, &state.icon);
        // The caller rebuilds the root, so this selection flag adds no invalidation.
        let _ = self
            .shell
            .timing_tabs
            .set_selected(self.shell.active_tab.index(self.speedrun_com.enabled()));
        self.sync_action_panel();

        match self.shell.active_tab {
            SplitsEditorTab::RealTime | SplitsEditorTab::GameTime => {
                self.shell.editor_panel.set_child(build_segments_table(
                    state,
                    &self.image_cache,
                    &self.segments.segment_rows,
                    &self.segments.group_names,
                    SegmentsTableHandles {
                        controls: self.controls.clone(),
                        hovered_row: self.segments.hovered_segment_row.clone(),
                        selected_segment: self.segments.selected_segment.clone(),
                        segment_icon_menu: self.segments.segment_icon_menu.clone(),
                        segment_icon_menu_source: self.segments.segment_icon_menu_source.clone(),
                        segment_icon_menu_row: self.segments.segment_icon_menu_row.clone(),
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
                let network_content = Some(Slot::new(self.speedrun_presentation.variables.clone()));
                self.shell
                    .editor_panel
                    .set_child(build_variables_editor_content(
                        &self.variables.variable_rows,
                        network_content,
                        self.language.clone(),
                        &self.appearance,
                        &self.controls,
                    ));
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
                self.language.get(),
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

    fn sync_active_tab_from_tabs(&mut self) -> bool {
        let next_tab = SplitsEditorTab::from_index(
            self.shell.timing_tabs.selected(),
            self.speedrun_com.enabled(),
        );

        let new_method = next_tab
            .timing_method()
            .filter(|&method| method != self.editor.selected_timing_method());
        if self.shell.active_tab == next_tab && new_method.is_none() {
            return false;
        }

        // Tab activation through the keyboard or accessibility need not blur
        // a cell. Its text still belongs to the outgoing timing method.
        self.commit_tab_inputs();
        self.shell.active_tab = next_tab;
        if let Some(method) = new_method {
            self.editor.select_timing_method(method);
        }
        true
    }

    pub fn apply_non_action_update(
        &mut self,
        update: Update<SplitsEditorWindowCommand>,
    ) -> Update<SplitsEditorWindowCommand> {
        if self.sync_active_tab_from_tabs() {
            if self.shell.active_tab == SplitsEditorTab::AutoSplitter {
                let runtime_sync = self
                    .auto_splitter_edit()
                    .sync_auto_splitter_settings_from_runtime();

                if runtime_sync.structure_changed {
                    self.auto_splitter_edit()
                        .refresh_auto_splitter_settings_panel();
                }
            }

            self.rebuild_root();

            return Update {
                needs_redraw: true,
                message: update.message,
                scroll_request: update.scroll_request,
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

        let (segment_validation_changed, segment_changed, selection_changed, variable_changed) =
            match self.shell.active_tab {
                SplitsEditorTab::RealTime | SplitsEditorTab::GameTime => (
                    self.segments_edit().sync_segment_input_validation(),
                    self.segments_edit().sync_editor_from_segment_inputs(),
                    self.segments_edit()
                        .sync_editor_selection_from_selected_row(),
                    false,
                ),
                SplitsEditorTab::Variables => (false, false, false, self.apply_variable_inputs()),
                SplitsEditorTab::AutoSplitter | SplitsEditorTab::Rules => {
                    (false, false, false, false)
                }
            };

        if site_metadata_changed {
            self.refresh_speedrun_content();
        }

        if selection_changed || segment_changed {
            let state = self.editor_state();
            self.segments_edit()
                .sync_selection_state_from_editor(&state);
        }

        Update {
            needs_redraw: update.needs_redraw
                || catalog_changed
                || selection_changed
                || segment_validation_changed
                || site_metadata_changed
                || numeric_metadata_changed
                || segment_changed
                || variable_changed
                || retry_requested
                || auto_splitter_selection_changed
                || auto_splitter_settings_changed,
            message: update.message,
            scroll_request: update.scroll_request,
        }
    }
}
