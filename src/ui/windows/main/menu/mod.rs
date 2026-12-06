//! Main-window menu snapshot capture, native opening and action dispatch.
//!
//! Application-menu policy is shared outside this window; the presentation child
//! owns popup composition. Workflows resolve prompts and file/timer methods apply
//! operations. Callers publish openings and deliver their selections on the UI thread.

use crate::{
    storage::documents::Kind,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        menu::model::{Command, KnownSplits, State},
        windows::main::{
            FileStep, MainWindow, MainWindowFile,
            menu::presentation::build_main_window_menu_entries,
        },
    },
    workflows::save_before_action::{MainWindowWorkflow, SplitsSave},
};
use livesplit_core::{Lang, event::CommandSink};
use livesplit_gui::{
    PopupCommandProducer, PopupResult, PopupSourceId, PopupValue, Window,
    accesskit::Action,
    diagnostics,
    dpi::PhysicalSize,
    graphics::Point,
    widgets::{ContextMenuTrigger, PopupMenuActionMap, PopupMenuHandle, Update},
};
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

mod presentation;

#[cfg(test)]
mod presentation_tests;

const MAIN_WINDOW_MENU_WIDTH: f64 = 260.0;

/// One published opening. Each action ID indexes this map, and any comparison
/// or file index inside the action indexes this same opening's state.
pub struct ContextMenu {
    source: PopupSourceId,
    actions: PopupMenuActionMap<Command>,
    state: State,
}

/// The timer's context menu between openings: the last opening published,
/// an accessibility request waiting for a frame, and the popup queue both go
/// through.
///
/// The two are independent rather than one state machine. Escape closes the
/// popup but keeps its opening, so a request can be queued while an opening
/// exists. Every publication attempt answers a queued request. A publication
/// the popup queue accepts replaces the previous opening, even if the runtime
/// later declines to show its popup; one the queue refuses keeps it. Only a
/// valid selection consumes an opening.
pub struct Opener {
    published: Option<ContextMenu>,
    // Accessibility actions arrive without a native window. A one-shot deadline
    // lets the same focus-anchored menu open even when the timer is stopped.
    open_deadline: Option<Instant>,
    popups: PopupCommandProducer,
}

impl Opener {
    pub fn new(popups: PopupCommandProducer) -> Self {
        Self {
            published: None,
            open_deadline: None,
            popups,
        }
    }

    /// When a queued accessibility request wants a frame to open the menu in.
    pub fn open_deadline(&self) -> Option<Instant> {
        self.open_deadline
    }

    /// Drop a queued accessibility request, returning whether there was one.
    pub fn take_request(&mut self) -> bool {
        self.open_deadline.take().is_some()
    }

    pub fn expanded(&self) -> bool {
        // The selection map survives Escape. Only the runtime knows whether
        // the native popup actually opened and when it was dismissed.
        self.published
            .as_ref()
            .and_then(|menu| menu.source.expanded())
            == Some(true)
    }

    /// AccessKit actions arrive without the borrowed window needed for placement.
    /// Defer opening to one owner frame. Closing uses the displayed opening's
    /// source so a late command cannot dismiss a different popup.
    pub fn handle_action(&mut self, action: Action) -> bool {
        match action {
            Action::Click | Action::Expand | Action::ShowContextMenu
                if self.open_deadline.is_none() && !self.expanded() =>
            {
                self.open_deadline = Some(Instant::now());
                true
            }
            Action::Collapse => {
                let pending = self.open_deadline.take().is_some();
                if let Some(menu) = &self.published
                    && menu.source.expanded() == Some(true)
                {
                    if let Err(error) = self.popups.request_popup_close(&menu.source) {
                        diagnostics::report(format_args!("Cannot close timer menu: {error}"));
                    }
                    return true;
                }
                pending
            }
            _ => false,
        }
    }

    /// Consume the opening `result` selects from, returning the command and
    /// the snapshot that assigned its indices.
    fn take_selection(&mut self, result: &PopupResult) -> Option<(Command, State)> {
        let menu = self.published.as_ref()?;
        let PopupValue::Menu(id) = result.for_source(&menu.source)? else {
            return None;
        };
        let command = *menu.actions.get(id)?;
        // Only a valid selection consumes the opening. A late reply from an
        // older popup must leave the current menu available to its own click.
        let selected = self.published.take()?;
        Some((command, selected.state))
    }

    /// Build the menu for `state` and hand it to `publish`, which returns
    /// whether the popup queue accepted it. Only an accepted publication
    /// replaces the previous opening.
    fn publish(
        &mut self,
        state: State,
        lang: Lang,
        publish: impl FnOnce(PopupSourceId, PopupMenuHandle, &PopupCommandProducer) -> bool,
    ) -> bool {
        // A pointer or keyboard opening also satisfies any queued accessibility request.
        self.open_deadline = None;
        let (entries, actions) = build_main_window_menu_entries(&state, lang);
        let source = PopupSourceId::new();
        source.observe_expansion();
        let opened = publish(source.clone(), PopupMenuHandle::new(entries), &self.popups);

        if opened {
            self.published = Some(ContextMenu {
                source,
                actions,
                state,
            });
        }

        opened
    }
}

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
            auto_splitter_active: self.auto_splitter.is_attached(),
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
            || state.auto_splitter_active != self.auto_splitter.is_attached()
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
        result: &PopupResult,
    ) -> Option<Update<MainWindowCommand>> {
        let (command, shown) = self.menu.take_selection(result)?;
        Some(self.apply_menu_selection(command, &shown))
    }

    /// Apply a selection on the UI thread. The caller must supply the snapshot
    /// that assigned the command's indices. File history can change while a
    /// popup is open, and the timer checks the chosen comparison at delivery.
    pub fn apply_menu_selection(
        &mut self,
        command: Command,
        shown: &State,
    ) -> Update<MainWindowCommand> {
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
                if let Some(comparison) = shown.comparisons.get(comparison_index) {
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
            Command::OpenKnownSplits(index) => self.open_known_file(
                Kind::Splits,
                shown
                    .known_splits
                    .get(index)
                    .map(|file| file.path.as_path()),
            ),
            Command::OpenKnownLayout(index) => self.open_known_file(
                Kind::Layout,
                shown.known_layouts.get(index).map(PathBuf::as_path),
            ),
        }
    }

    fn open_known_file(&self, kind: Kind, path: Option<&Path>) -> Update<MainWindowCommand> {
        let Some(path) = path else {
            return Update::none();
        };

        if self.config.read(|config| config.knows_file(kind, path)) {
            Update::redraw_with(MainWindowCommand::OpenKnown(kind, path.to_owned()))
        } else {
            Update::none()
        }
    }

    pub fn context_menu_expanded(&self) -> bool {
        self.menu.expanded()
    }

    pub fn handle_context_menu_action(&mut self, action: Action) -> bool {
        self.menu.handle_action(action)
    }

    pub fn open_context_menu(&mut self, window: &Window, cursor_position: Option<Point>) -> bool {
        let Some(cursor_position) =
            cursor_position.or(self.pointer.map(|pointer| pointer.position))
        else {
            return false;
        };

        self.publish_context_menu(|source, handle, popups| {
            handle.open_context_menu(
                window,
                source,
                ContextMenuTrigger::Pointer(cursor_position),
                MAIN_WINDOW_MENU_WIDTH,
                popups,
            )
        })
    }

    pub fn open_keyboard_context_menu(&mut self, window: &Window) -> bool {
        // The timer has no focused child. Place the menu's top-left corner at
        // the client area's center, independently of pointer history. Query the
        // actual surface here: a layout's requested size can precede OS resizing.
        // Popup placement still handles screen-edge constraints normally.
        self.publish_context_menu(|source, handle, popups| {
            handle.open_context_menu(
                window,
                source,
                ContextMenuTrigger::Focus(keyboard_context_menu_anchor(
                    window.surface_size(),
                    window.scale_factor(),
                )),
                MAIN_WINDOW_MENU_WIDTH,
                popups,
            )
        })
    }

    fn publish_context_menu(
        &mut self,
        publish: impl FnOnce(PopupSourceId, PopupMenuHandle, &PopupCommandProducer) -> bool,
    ) -> bool {
        let state = self.menu_state();
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.languages.automatic));
        self.menu.publish(state, lang, publish)
    }
}

#[cfg(test)]
mod tests {
    //! Windowless menu selection fixtures and keyboard placement checks.
    //! The anchor is the menu's top-left corner, expressed in logical client units.

    use crate::ui::windows::main::menu::*;

    impl MainWindow {
        /// Capture the source and action ID of a newly opened test menu.
        #[track_caller]
        pub fn capture_context_menu_item(&mut self, command: Command) -> PopupResult {
            self.publish_context_menu(|_, _, _| true);
            let menu = self.menu.published.as_ref().unwrap();
            let id = presentation_tests::id(&menu.actions, command);
            PopupResult::new(menu.source.clone(), PopupValue::Menu(id))
        }

        /// Attempt a publication the popup queue refuses.
        #[track_caller]
        pub fn refuse_context_menu_publication(&mut self) {
            assert!(!self.publish_context_menu(|_, _, _| false));
        }

        /// Dispatch against the current snapshot in windowless command fixtures.
        pub fn apply_menu_command(&mut self, command: Command) -> Update<MainWindowCommand> {
            self.apply_menu_selection(command, &self.menu_state())
        }
    }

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
