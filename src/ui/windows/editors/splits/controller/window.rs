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
            main_window_icon,
        },
    },
};
use livesplit_gui::{
    FrameRequest, WindowDefinition, WindowTheme,
    accesskit::ActionRequest,
    dpi::LogicalSize,
    input::{ElementState, MouseButton},
    widgets::{Event, Update, Widget},
};

impl SplitsEditorWindow {
    fn history_description(&self) -> &'static str {
        self.shell.history.description(self.language.get())
    }
}

impl WindowContent for SplitsEditorWindow {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        WindowDefinition::new(
            SPLITS_EDITOR_WINDOW_KEY,
            self.resolve(Label::SplitsEditorTitle),
        )
        .navigation(self.shell.history.availability())
        .icon(main_window_icon())
        .resizable(true)
        .surface_size(LogicalSize::new(800.0, f64::from(SPLITS_EDITOR_MIN_HEIGHT)))
        .min_surface_size(LogicalSize::new(
            f64::from(SPLITS_EDITOR_MIN_WIDTH),
            f64::from(SPLITS_EDITOR_MIN_HEIGHT),
        ))
        .theme(theme)
    }

    widget_accessibility!(shell.root, description = history_description);
}

impl SplitsEditorWindow {
    /// The auto splitter tab's own wake-ups: its settings poll while it is
    /// due, and the deadline of a path edit still being typed.
    fn auto_splitter_deadlines(&self) -> FrameRequest {
        let auto_splitter_poll = self
            .auto_splitter
            .should_poll_auto_splitter_settings(
                self.shell.active_tab == SplitsEditorTab::AutoSplitter,
            )
            .then_some(self.auto_splitter.next_auto_splitter_settings_poll_at);
        FrameRequest::deadline(auto_splitter_poll).merge(FrameRequest::deadline(
            self.auto_splitter.auto_splitter_path_edit_deadline,
        ))
    }
}

impl livesplit_gui::WindowPresentation for SplitsEditorWindow {
    widget_presentation!(shell.root, deadlines = auto_splitter_deadlines);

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
        if let Event::Navigate(direction) = event {
            return self.navigate(direction).handled_key();
        }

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
