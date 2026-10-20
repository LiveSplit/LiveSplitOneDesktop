//! Main-window menu snapshot capture, native opening and action dispatch.
//!
//! Child modules own windowless menu policy and localized composition. Application
//! workflows resolve prompts and file/timer methods apply operations. Callers use
//! the UI thread; action precedence and backend focus policy retain their order.

use livesplit_core::event::CommandSink;
use livesplit_gui::{
    PopupValue,
    skia_safe::Point,
    widgets::{WidgetUpdate, open_popup_menu},
    winit::{dpi::PhysicalSize, window::Window},
};

use crate::{
    window_commands::{AuxiliaryWindow, MainWindowCommand},
    windows::{
        MainWindowWorkflow,
        main_window::{FileActionResult, MainWindow},
    },
};
pub use model::MainWindowMenuAction;
use model::MainWindowMenuState;
use presentation::build_main_window_menu_entries;

mod model;
mod presentation;

const MAIN_WINDOW_MENU_WIDTH: f64 = 260.0;

fn keyboard_context_menu_anchor(size: PhysicalSize<u32>, scale_factor: f64) -> Point {
    let size = size.to_logical::<f64>(scale_factor);
    Point::new((size.width / 2.0) as f32, (size.height / 2.0) as f32)
}

// File failures are returned with the selected action rather than stored for a
// future menu selection. Workflow callers use the same owned error directly.
fn file_action_update(result: FileActionResult) -> WidgetUpdate<MainWindowCommand> {
    match result {
        Ok(changed) => WidgetUpdate::redraw_if(changed),
        Err(error) => WidgetUpdate::redraw_with(error.into_command()),
    }
}

impl MainWindow {
    fn menu_state(&self) -> MainWindowMenuState {
        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");

        MainWindowMenuState {
            current_phase: timer.current_phase(),
            current_split_index: timer.current_split_index(),
            segment_count: timer.run().len(),
            current_comparison: timer.current_comparison().to_owned(),
            comparisons: timer.run().comparisons().map(str::to_owned).collect(),
            current_timing_method: timer.current_timing_method(),
        }
    }

    pub fn apply_popup_result(
        &mut self,
        result: &livesplit_gui::PopupResult,
    ) -> Option<WidgetUpdate<MainWindowCommand>> {
        let PopupValue::Menu(id) = result.for_source(&self.context_menu_source)? else {
            return None;
        };

        let action = *self.context_menu_actions.get(id)?;

        let update = match action {
            MainWindowMenuAction::EditSplits => WidgetUpdate::redraw_with(
                MainWindowCommand::OpenWindow(AuxiliaryWindow::SplitsEditor),
            ),
            MainWindowMenuAction::EditLayout => WidgetUpdate::redraw_with(
                MainWindowCommand::OpenWindow(AuxiliaryWindow::LayoutEditor),
            ),
            MainWindowMenuAction::Settings => {
                WidgetUpdate::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::Settings))
            }
            MainWindowMenuAction::About => {
                WidgetUpdate::redraw_with(MainWindowCommand::OpenWindow(AuxiliaryWindow::About))
            }
            MainWindowMenuAction::NewSplits => WidgetUpdate::redraw_with(
                MainWindowCommand::BeginWorkflow(MainWindowWorkflow::NewSplits),
            ),
            MainWindowMenuAction::NewLayout => WidgetUpdate::redraw_with(
                MainWindowCommand::BeginWorkflow(MainWindowWorkflow::NewLayout),
            ),
            MainWindowMenuAction::OpenSplits => WidgetUpdate::redraw_with(
                MainWindowCommand::BeginWorkflow(MainWindowWorkflow::OpenSplits),
            ),
            MainWindowMenuAction::OpenLayout => WidgetUpdate::redraw_with(
                MainWindowCommand::BeginWorkflow(MainWindowWorkflow::OpenLayout),
            ),
            MainWindowMenuAction::SaveSplits => file_action_update(self.save_splits()),
            MainWindowMenuAction::SaveSplitsAs => file_action_update(self.save_splits_as()),
            MainWindowMenuAction::SaveLayout => file_action_update(self.save_layout()),
            MainWindowMenuAction::SaveLayoutAs => file_action_update(self.save_layout_as()),
            MainWindowMenuAction::StartTimer | MainWindowMenuAction::Split => {
                drop(self.command_sink.split_or_start());
                WidgetUpdate::redraw()
            }
            MainWindowMenuAction::Reset => {
                drop(self.command_sink.reset(None));
                WidgetUpdate::redraw()
            }
            MainWindowMenuAction::UndoSplit => {
                drop(self.command_sink.undo_split());
                WidgetUpdate::redraw()
            }
            MainWindowMenuAction::SkipSplit => {
                drop(self.command_sink.skip_split());
                WidgetUpdate::redraw()
            }
            MainWindowMenuAction::TogglePause => {
                drop(self.command_sink.toggle_pause_or_start());
                WidgetUpdate::redraw()
            }
            MainWindowMenuAction::UndoAllPauses => {
                drop(self.command_sink.undo_all_pauses());
                WidgetUpdate::redraw()
            }
            MainWindowMenuAction::Exit => WidgetUpdate::redraw_with(
                MainWindowCommand::BeginWorkflow(MainWindowWorkflow::Exit),
            ),
            MainWindowMenuAction::SetComparison(comparison_index) => {
                if let Some(comparison) = self.menu_state().comparisons.get(comparison_index) {
                    drop(
                        self.command_sink
                            .set_current_comparison(comparison.clone().into()),
                    );
                    WidgetUpdate::redraw()
                } else {
                    WidgetUpdate::none()
                }
            }
            MainWindowMenuAction::SetTimingMethod(timing_method) => {
                drop(self.command_sink.set_current_timing_method(timing_method));
                WidgetUpdate::redraw()
            }
        };

        Some(update)
    }

    pub fn open_context_menu(
        &mut self,
        window: &dyn Window,
        cursor_position: Option<Point>,
    ) -> bool {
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

    pub fn open_keyboard_context_menu(&mut self, window: &dyn Window) -> bool {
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
            self.main_window_dialog_state(),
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
