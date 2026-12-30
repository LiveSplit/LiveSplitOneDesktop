//! The application's side of the GUI runtime's `Application` trait.
//!
//! The runtime asks which windows should exist and for their content, and
//! reports native events: close requests, opened files, application
//! activation, system appearance changes, and its background and wake
//! handles once they exist.
//! Most callbacks hand the event to the module that decides about it, so
//! the policy lives in the sibling modules rather than here.

use crate::{
    app::{
        LiveSplitOne,
        windows::dispatch::{RoutedContent, WindowCommand},
    },
    storage::config::Config,
    timer::commands::PendingMainWindowCommand,
    ui::windows::{LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY, MainWindowAction},
};
use livesplit_core::event;
use livesplit_gui::{
    Application, FontContext, FullscreenMode, GuiResult, NativeModalHost, QuitReason, QuitResponse,
    WindowDefinition, WindowKey, WindowPresentation, WindowTheme, menu_bar,
    theme::{CaretWidth, Contrast, Motion, TextScale},
    widgets::Update,
};
use std::{mem, path::PathBuf};

impl Application for LiveSplitOne {
    type Command = WindowCommand;
    type Content<'a> = RoutedContent<'a>;

    fn menu_bar(&mut self) -> Option<&menu_bar::Definition> {
        self.refresh_native_menu();
        self.menu_bar.bar()
    }

    fn on_menu_command(&mut self, command: menu_bar::Command) {
        self.apply_native_menu(command);
    }

    fn requires_background_activity(&self) -> bool {
        self.windows
            .main()
            .is_some_and(|main| main.requires_background_activity())
    }

    fn content(&self, key: WindowKey) -> Option<&dyn WindowPresentation> {
        self.windows
            .get(key)
            .map(|window| window as &dyn WindowPresentation)
    }

    fn content_mut(&mut self, key: WindowKey) -> Option<Self::Content<'_>> {
        // The content carries the explicit application redraw input next to
        // the selected window. Resize/scale callbacks can change shared layout
        // state and therefore retain their application-wide redraw policy
        // rather than only repainting the owner.
        let window = self.windows.get_mut(key)?;
        Some(RoutedContent {
            window,
            redraw: &mut self.global_redraw_requested,
        })
    }

    fn apply_window_update(&mut self, update: Update<Self::Command>) -> bool {
        self.apply_update(update)
    }

    fn on_background_ready(&mut self, executor: livesplit_gui::BackgroundExecutor) {
        if let Some(main) = self.windows.main_mut() {
            main.enable_background(executor.clone());
        }

        self.background = Some(executor);
    }

    fn on_wake_ready(&mut self, wake: livesplit_gui::WakeHandle) {
        self.pending_main_window_commands.bind_wake(wake);
    }

    fn on_activation_changed(&mut self, active: bool) {
        if let Some(main) = self.windows.main_mut() {
            main.set_application_active(active);
        }
    }

    fn on_fonts_ready(&mut self, fonts: &FontContext) {
        if let Some(main) = self.windows.main_mut() {
            main.set_fonts(fonts.clone());
        }

        self.fonts = Some(fonts.clone());
        self.sync_text_locale();
    }

    fn on_background_work(&mut self) {
        self.take_file_choice_answer();
        self.take_dialog_link_results();

        if let Some(about) = self.windows.about_mut() {
            self.global_redraw_requested |= about.take_image_results();
        }

        if let Some(editor) = self.windows.splits_editor_mut() {
            let update = editor.take_speedrun_com_result();
            self.global_redraw_requested |= self.apply_update(update);
        }

        if let Some(main) = self.windows.main_mut() {
            let update = main.on_background_work();
            self.global_redraw_requested |= self.apply_update(update);
        }

        if let Some(editor) = self.windows.splits_editor_mut() {
            self.global_redraw_requested |= editor.take_background_result();
        }
    }

    fn hardware_acceleration(&self) -> bool {
        self.ui_state.startup_hardware_acceleration
    }

    fn take_global_redraw_request(&mut self) -> bool {
        let mut needs_redraw = mem::take(&mut self.global_redraw_requested);
        needs_redraw |= self.pending_main_window_commands.take_timer_changed();
        // Layout editor changes show in the timer window, which a stopped
        // timer repaints only on request. The application can only request
        // every window, which also repaints the editor that already redraws
        // for the change; edits are user-paced, so that stays cheap.
        needs_redraw |= self.shared_layout.take_preview_changed();

        for command in self.pending_main_window_commands.drain() {
            match command {
                PendingMainWindowCommand::Reset {
                    attempt,
                    completion,
                } => {
                    self.begin_main_window_reset(attempt, completion);
                    needs_redraw = true;
                }
                PendingMainWindowCommand::PreviousComparison => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::PreviousComparison);
                }
                PendingMainWindowCommand::NextComparison => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::NextComparison);
                }
                PendingMainWindowCommand::SetComparison { name, completion } => {
                    let result = self
                        .windows
                        .main_mut()
                        .ok_or(event::Error::Unsupported)
                        .and_then(|window| window.set_current_comparison(name));
                    needs_redraw |= result.is_ok();
                    // The menu needs only the effect and drops its receiver.
                    let _ = completion.send(result);
                }
                PendingMainWindowCommand::ToggleTimingMethod => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::ToggleTimingMethod);
                }
                PendingMainWindowCommand::SetTimingMethod(method) => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::SetTimingMethod(method));
                }
            }
        }

        self.save_completed_reset();
        needs_redraw || mem::take(&mut self.global_redraw_requested)
    }

    fn windows(&self) -> Vec<WindowDefinition> {
        // Read the live selection once so existing windows and newly opened
        // dialogs use the same preview (or restored) native-theme preference.
        let theme = self.ui_state.selected_theme.to_window_theme();
        let mut windows: Vec<_> = self
            .windows
            .iter()
            .map(|window| window.definition(theme))
            .collect();
        // Editing lowers the timer's stacking level, but must not evict it
        // from the game's Space. Auxiliary windows share that Space without
        // following the timer onto every desktop. Keep native class eligibility
        // stable even when disabled: AppKit cannot safely toggle nonactivation
        // after creation. Native backends decide how to implement this policy.
        let enabled = self.config.read(Config::always_on_top);
        for window in &mut windows {
            window.fullscreen_overlay = true;
            window.fullscreen_mode = if !enabled {
                FullscreenMode::Disabled
            } else if window.key == MAIN_WINDOW_KEY {
                FullscreenMode::Overlay
            } else {
                FullscreenMode::Auxiliary
            };
        }
        windows.sort_by_key(|window| window.key.raw());
        windows
    }

    fn on_window_close_requested(&mut self, key: WindowKey) -> bool {
        if key == MAIN_WINDOW_KEY {
            // Keep native removal deferred to the established workflow even
            // when it completes synchronously. Window reconciliation remains
            // responsible for releasing popups and ordinary native resources.
            drop(self.on_quit_requested(QuitReason::WindowClose));
            false
        } else if key == LAYOUT_EDITOR_WINDOW_KEY {
            self.close_layout_editor(false);
            true
        } else {
            self.close_window(key);
            true
        }
    }

    fn on_quit_requested(&mut self, reason: QuitReason) -> QuitResponse {
        self.request_quit(reason)
    }

    fn on_open_files(&mut self, paths: Vec<PathBuf>) {
        self.enqueue_documents(paths);
    }

    fn on_reopen(&mut self) -> Option<WindowKey> {
        self.reopen_target()
    }

    fn on_lifecycle_work(&mut self) {
        self.process_pending_documents();
    }

    fn on_window_opened(&mut self, key: WindowKey, modal_host: NativeModalHost) -> GuiResult<()> {
        // Any window may ask for a file chooser, which belongs to the window
        // that asked; the host also lowers an always-on-top timer meanwhile.
        self.windows.set_modal_host(key, modal_host);
        Ok(())
    }

    fn on_window_closed(&mut self, key: WindowKey) {
        self.close_window(key);
    }

    fn on_system_theme_changed(&mut self, theme: Option<WindowTheme>) {
        self.sync_system_theme(theme);
    }

    fn on_motion_changed(&mut self, motion: Motion) {
        self.sync_motion(motion);
    }

    fn on_contrast_changed(&mut self, contrast: Contrast) {
        self.sync_contrast(contrast);
    }

    fn on_text_scale_changed(&mut self, scale: TextScale) {
        self.sync_text_scale(scale);
    }

    fn on_caret_width_changed(&mut self, width: CaretWidth) {
        self.sync_caret_width(width);
    }
}
