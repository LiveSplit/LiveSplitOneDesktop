//! Owns the existing startup load sequence and its returned application dependencies.
//! Window construction remains in the parent and preference publication in its own
//! module. Callers load once before creating the shell; config-derived UI globals
//! are applied before the configured timer and layout are constructed, as before.

use livesplit_core::Timer;

use super::{AppBootstrap, AppUiState};
use crate::{
    config::{Config, SharedConfig},
    shared_layout::SharedLayout,
    timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
};

impl AppBootstrap {
    pub(super) fn load() -> Self {
        let config = SharedConfig::load();
        let ui_state = config.read(AppUiState::from_config);
        ui_state.apply_to_globals();

        let run = config.update(Config::parse_run_or_default);
        let mut timer = Timer::new(run).expect("configured run should open in a timer");
        config.read(|config| config.configure_timer(&mut timer));
        let layout = config.update(|config| config.parse_layout_or_default(&timer));
        let window_size = config.read(Config::main_window_size);

        Self {
            config,
            ui_state,
            timer,
            shared_layout: SharedLayout::new(layout, window_size),
            main_window_command_blocker: MainWindowCommandBlocker::default(),
            pending_main_window_commands: PendingMainWindowCommandQueue::default(),
        }
    }
}
