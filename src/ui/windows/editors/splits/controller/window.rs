//! The splits editor's window trait implementations: its native window
//! definition, presentation and event dispatch.
//!
//! These adapt the runtime's window callbacks to the controller in the parent
//! module, which owns what each action does. Nothing here keeps state of its
//! own; callers dispatch on the UI thread like the rest of the controller.

use crate::{
    localization::Label,
    ui::{
        commands::SplitsEditorWindowCommand,
        windows::{
            SPLITS_EDITOR_WINDOW_KEY, WindowContent, WindowWidget,
            editors::splits::{
                SplitsEditorWindow,
                shell::{
                    action::{SplitsEditorCommand, SplitsEditorTab},
                    layout::{
                        SPLITS_EDITOR_MIN_HEIGHT, SPLITS_EDITOR_MIN_WIDTH, splits_editor_root,
                    },
                },
            },
            main_window_icon, widget_accessibility_tree,
        },
    },
};
use livesplit_gui::{
    AccessibilityTreeState, EditingContext, FontContext, FrameRequest, GuiResult, NativeSwitches,
    NativeTextBodies, WindowDefinition, WindowTheme,
    accesskit::ActionRequest,
    dpi::LogicalSize,
    graphics::Canvas,
    input::{CursorIcon, ElementState, MouseButton},
    widgets::{Event, LabelHit, RenderState, Update, Widget},
};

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
        widget_accessibility_tree(&mut self.shell.root, window_title, fonts, width, height)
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

    fn inspect_label(&mut self, hit: LabelHit<'_>) {
        let _ = self.shell.root.handle_event(Event::InspectLabel(hit));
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

        for (handle, label) in [
            (&self.metadata.game_name, Label::Game),
            (&self.metadata.category_name, Label::Category),
            (&self.metadata.offset, Label::StartTimerAt),
            (&self.metadata.attempts, Label::Attempts),
        ] {
            handle.with_field_mut(|field| field.data.label = self.resolve(label));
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

        let should_sync_editor = event.is_text_transfer_edit()
            || matches!(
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

        let continuing_text_edit = if let Event::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            position,
            ..
        } = &event
        {
            let continuing =
                position.is_some_and(|point| self.shell.root.contains_focused_text(point));
            if !continuing {
                // A press can change the active row even without focusing text.
                // Submit to the previous row before dispatching the press. The
                // widget tree owns focus and will deliver any actual blur.
                self.segments_edit().commit_segment_drafts();
            }
            continuing
        } else {
            false
        };

        let update = self.shell.root.handle_event(event);

        if let Some(action) = update.message {
            // A press on the text can also narrow or extend the row selection.
            // Its field is still being edited, so apply that selection without
            // submitting or reformatting the text underneath the caret.
            if continuing_text_edit && let SplitsEditorCommand::Segments(command) = action.command {
                return self.handle_segments_command(command);
            }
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
                ..update.replace_message(None)
            };
        }

        if !should_sync_editor {
            return update.replace_message(None);
        }

        self.apply_non_action_update(update.replace_message(None))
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

        self.apply_non_action_update(update.replace_message(None))
    }
}
