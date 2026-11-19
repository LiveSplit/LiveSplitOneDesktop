//! Main-window menu snapshot capture, native opening and action dispatch.
//!
//! Application-menu policy is shared outside this window; the presentation child
//! owns popup composition. Workflows resolve prompts and file/timer methods apply
//! operations. Callers use the UI thread; action precedence and backend focus
//! policy retain their order.

use crate::{
    application_menu::{Command, KnownSplits, State},
    document::Kind,
    run_workflow::SplitsSave,
    window_commands::{AuxiliaryWindow, MainWindowCommand},
    windows::{
        MainWindowWorkflow,
        main_window::{
            FileStep, MainWindow, MainWindowFile,
            menu::presentation::build_main_window_menu_entries,
        },
    },
};
use livesplit_core::event::CommandSink;
use livesplit_gui::{
    PopupValue, Window,
    dpi::PhysicalSize,
    graphics::Point,
    widgets::{Update, open_popup_menu},
};
use std::path::{Path, PathBuf};

mod presentation;

#[cfg(test)]
mod presentation_tests;

const MAIN_WINDOW_MENU_WIDTH: f64 = 260.0;

fn keyboard_context_menu_anchor(size: PhysicalSize<u32>, scale_factor: f64) -> Point {
    let size = size.to_logical::<f64>(scale_factor);
    Point::new((size.width / 2.0) as f32, (size.height / 2.0) as f32)
}

// File failures are returned with the selected action rather than stored for a
// future menu selection. Workflow callers use the same owned error directly. A
// save that needs a path asks the application for a chooser; nothing follows
// it, since the menu starts no workflow.
fn file_step_update(step: FileStep) -> Update<MainWindowCommand> {
    match step {
        FileStep::Finished(Ok(outcome)) => Update::redraw_if(outcome.changed()),
        FileStep::Finished(Err(error)) => Update::redraw_with(error.into_command()),
        FileStep::Choose(chooser, file) => {
            Update::redraw_with(MainWindowCommand::ChooseFile(chooser, file))
        }
    }
}

impl MainWindow {
    /// Copy owned menu metadata under one timer read lock. Release the lock
    /// before localization, native menu construction or command effects.
    pub fn menu_state(&self) -> State {
        let (known_splits, current_splits_path, known_layouts, current_layout_path) =
            self.config.read(|config| {
                let known_splits = config
                    .known_splits()
                    .map(|(game, category, path)| KnownSplits {
                        game: game.to_owned(),
                        category: category.to_owned(),
                        path: path.to_owned(),
                    })
                    .collect();
                let known_layouts = config.known_layouts().map(Path::to_owned).collect();

                (
                    known_splits,
                    config.current_splits_path(),
                    known_layouts,
                    config.current_layout_path(),
                )
            });

        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");

        State {
            current_phase: timer.current_phase(),
            auto_splitter_active: self.auto_splitter_path.is_some(),
            editing_splits: self.command_sink.editing_splits(),
            editing_auto_splitter: self.editing_auto_splitter,
            current_split_index: timer.current_split_index(),
            segment_count: timer.run().len(),
            current_comparison: timer.current_comparison().to_owned(),
            comparisons: timer.run().comparisons().map(str::to_owned).collect(),
            current_timing_method: timer.current_timing_method(),
            splits_modified: timer.run().has_been_modified(),
            layout_modified: self.shared_layout.is_modified(),
            known_splits,
            current_splits_path,
            known_layouts,
            current_layout_path,
        }
    }

    /// Check a native menu cache without cloning names or scanning segments.
    /// The read lock ends before any localization, native calls or workflows.
    pub fn menu_state_matches(&self, state: &State) -> bool {
        let known_matches = self.config.read(|config| {
            state
                .known_splits
                .iter()
                .map(|known| {
                    (
                        known.game.as_str(),
                        known.category.as_str(),
                        known.path.as_path(),
                    )
                })
                .eq(config.known_splits())
                && state.current_splits_path.as_deref() == config.current_splits()
                && state
                    .known_layouts
                    .iter()
                    .map(PathBuf::as_path)
                    .eq(config.known_layouts())
                && state.current_layout_path.as_deref() == config.current_layout()
        });

        if !known_matches
            || state.auto_splitter_active != self.auto_splitter_path.is_some()
            || state.editing_splits != self.command_sink.editing_splits()
            || state.editing_auto_splitter != self.editing_auto_splitter
        {
            return false;
        }

        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");
        state.current_phase == timer.current_phase()
            && state.current_split_index == timer.current_split_index()
            && state.segment_count == timer.run().len()
            && state.current_comparison == timer.current_comparison()
            && state
                .comparisons
                .iter()
                .map(String::as_str)
                .eq(timer.run().comparisons())
            && state.current_timing_method == timer.current_timing_method()
            && state.splits_modified == timer.run().has_been_modified()
            && state.layout_modified == self.shared_layout.is_modified()
    }

    pub fn apply_popup_result(
        &mut self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<Update<MainWindowCommand>> {
        let PopupValue::Menu(id) = result.for_source(&self.context_menu_source)? else {
            return None;
        };

        let action = *self.context_menu_actions.get(id)?;

        Some(self.apply_menu_command(action))
    }

    /// Apply an application-menu command through the existing timer and file
    /// workflows. Native menu callbacks must enqueue the command for UI-thread
    /// delivery, never reenter window content while it is borrowed.
    pub fn apply_menu_command(&mut self, command: Command) -> Update<MainWindowCommand> {
        match command {
            Command::AutoSplitter => {
                Update::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::AutoSplitter))
            }
            Command::EditSplits => {
                Update::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::SplitsEditor))
            }
            Command::EditLayout => {
                Update::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::LayoutEditor))
            }
            Command::Settings => {
                Update::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::Settings))
            }
            Command::About => {
                Update::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::About))
            }
            Command::NewSplits => Update::redraw_with(MainWindowCommand::BeginWorkflow(
                MainWindowWorkflow::NewSplits,
            )),
            Command::NewLayout => Update::redraw_with(MainWindowCommand::BeginWorkflow(
                MainWindowWorkflow::NewLayout,
            )),
            Command::OpenSplits => Update::redraw_with(MainWindowCommand::BeginWorkflow(
                MainWindowWorkflow::OpenSplits,
            )),
            Command::OpenLayout => Update::redraw_with(MainWindowCommand::BeginWorkflow(
                MainWindowWorkflow::OpenLayout,
            )),
            Command::SaveSplits => file_step_update(self.save_splits(SplitsSave::Current)),
            Command::SaveSplitsAs => file_step_update(FileStep::choose(
                self,
                MainWindowFile::SaveSplits(SplitsSave::Current),
            )),
            Command::SaveLayout => file_step_update(self.save_layout()),
            Command::SaveLayoutAs => {
                file_step_update(FileStep::choose(self, MainWindowFile::SaveLayout))
            }
            // A module can change the phase between opening the menu and
            // clicking the item. Let core check the displayed operation under
            // the timer lock, so an obsolete Start cannot split a live run.
            Command::StartTimer => {
                drop(self.command_sink.start());
                Update::redraw()
            }
            Command::Split => {
                drop(self.command_sink.split());
                Update::redraw()
            }
            Command::Reset => {
                drop(self.command_sink.reset(None));
                Update::redraw()
            }
            Command::UndoSplit => {
                drop(self.command_sink.undo_split());
                Update::redraw()
            }
            Command::SkipSplit => {
                drop(self.command_sink.skip_split());
                Update::redraw()
            }
            Command::Pause => {
                drop(self.command_sink.pause());
                Update::redraw()
            }
            Command::Resume => {
                drop(self.command_sink.resume());
                Update::redraw()
            }
            Command::UndoAllPauses => {
                drop(self.command_sink.undo_all_pauses());
                Update::redraw()
            }
            Command::Exit => {
                Update::redraw_with(MainWindowCommand::BeginWorkflow(MainWindowWorkflow::Exit))
            }
            Command::SetComparison(comparison_index) => {
                if let Some(comparison) = self.menu_state().comparisons.get(comparison_index) {
                    drop(
                        self.command_sink
                            .set_current_comparison(comparison.clone().into()),
                    );

                    Update::redraw()
                } else {
                    Update::none()
                }
            }
            Command::SetTimingMethod(timing_method) => {
                drop(self.command_sink.set_current_timing_method(timing_method));
                Update::redraw()
            }
            Command::OpenKnownSplits(index) => {
                // The index came from a snapshot of this same configuration
                // order; a file forgotten since then opens nothing.
                let path = self.config.read(|config| {
                    config
                        .known_splits()
                        .nth(index)
                        .map(|(_, _, path)| path.to_owned())
                });

                match path {
                    Some(path) => {
                        Update::redraw_with(MainWindowCommand::OpenKnown(Kind::Splits, path))
                    }
                    None => Update::none(),
                }
            }
            Command::OpenKnownLayout(index) => {
                // As for known splits, a layout forgotten since the snapshot
                // opens nothing.
                let path = self
                    .config
                    .read(|config| config.known_layouts().nth(index).map(Path::to_owned));

                match path {
                    Some(path) => {
                        Update::redraw_with(MainWindowCommand::OpenKnown(Kind::Layout, path))
                    }
                    None => Update::none(),
                }
            }
        }
    }

    pub fn open_context_menu(&mut self, window: &Window, cursor_position: Option<Point>) -> bool {
        let Some(cursor_position) = cursor_position.or(self.cursor_position) else {
            return false;
        };

        self.refresh_context_menu();

        let opened = open_popup_menu(
            window,
            self.context_menu_source.clone(),
            self.context_menu.clone(),
            cursor_position,
            MAIN_WINDOW_MENU_WIDTH,
            &self.popups,
        );

        self.hotkey_focus
            .context_menu_opened(opened, &mut self.suppress_focus_loss_from_context_menu);
        opened
    }

    pub fn open_keyboard_context_menu(&mut self, window: &Window) -> bool {
        self.refresh_context_menu();

        // The timer has no focused child. Place the menu's top-left corner at
        // the client area's center, independently of pointer history. Query the
        // actual surface here: a layout's requested size can precede OS resizing.
        // Popup placement still handles screen-edge constraints normally.
        let opened = self.context_menu.open_from_keyboard(
            window,
            self.context_menu_source.clone(),
            keyboard_context_menu_anchor(window.surface_size(), window.scale_factor()),
            MAIN_WINDOW_MENU_WIDTH,
            &self.popups,
        );

        self.hotkey_focus
            .context_menu_opened(opened, &mut self.suppress_focus_loss_from_context_menu);
        opened
    }

    fn refresh_context_menu(&mut self) {
        // Entries and their mapping are published together, only on menu open.
        // No arithmetic namespace can turn a comparison into another command.
        let (entries, actions) = build_main_window_menu_entries(
            &self.menu_state(),
            self.config
                .read(|config| Self::configured_language(config, &self.automatic_language)),
        );

        self.context_menu.set_entries(entries);
        self.context_menu_actions = actions;
    }
}

#[cfg(test)]
mod tests {
    //! Keyboard menu placement without native windows or persisted layout state.
    //! The anchor is the menu's top-left corner, expressed in logical client units.

    use crate::windows::main_window::menu::*;

    #[test]
    fn keyboard_menu_starts_at_client_center_after_resizing_or_scaling() {
        for (size, scale, expected) in [
            ((320, 480), 1.0, (160.0, 240.0)),
            ((800, 600), 1.0, (400.0, 300.0)),
            ((800, 600), 2.0, (200.0, 150.0)),
            ((600, 900), 1.5, (200.0, 300.0)),
            ((321, 479), 1.0, (160.5, 239.5)),
        ] {
            assert_eq!(
                keyboard_context_menu_anchor(PhysicalSize::new(size.0, size.1), scale),
                Point::new(expected.0, expected.1),
            );
        }
    }
}
