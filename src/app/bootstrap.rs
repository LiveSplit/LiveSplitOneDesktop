//! Loads what the application starts from: the configuration, the UI
//! preferences derived from it, and the timer and layout it describes.
//!
//! The application loads once, before it creates any window; creating the
//! windows from this state is `LiveSplitOne::new`'s job.

#[cfg(not(test))]
use crate::platform::locale;
use crate::{
    app::{AppBootstrap, AppUiState},
    layout::shared::SharedLayout,
    localization,
    storage::config::{Config, SharedConfig},
    timer::commands::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
};
use livesplit_core::Timer;

impl AppBootstrap {
    pub fn load() -> Self {
        let (config, config_recovery_path) = SharedConfig::load();
        // Keep detection lazy: an explicit language must not sample the OS until
        // some consumer first needs Automatic. Every consumer shares this input.
        let automatic_language = localization::AutomaticLanguage::from_system_locales(|| {
            #[cfg(not(test))]
            let observed = locale::system_locales();
            // Unit tests always observe English as the system locale;
            // composition never depends on the host locale during ordinary tests.
            #[cfg(test)]
            let observed = Some("en".to_owned());
            observed
        });
        let ui_state = config.read(|config| AppUiState::from_config(config, automatic_language));

        // File/default operations use saved preferences, independently of the live
        // selection that settings can preview later. Resolve Automatic at this
        // composition boundary so configuration needs no ambient language state.
        let lang = config.read(|config| {
            ui_state
                .automatic_language
                .resolve(config.selected_language())
        });
        let run = config.update(|config| config.parse_run_or_default(lang));
        let mut timer = Timer::new(run)
            .expect("configured and default runs are validated to contain at least one segment");
        config.read(|config| config.configure_timer(&mut timer));
        let layout = config.update(|config| config.parse_layout_or_default(&timer, lang));
        let window_size = config.read(Config::main_window_size);

        Self {
            config,
            config_recovery_path,
            ui_state,
            timer,
            shared_layout: SharedLayout::new(layout, window_size),
            hotkey_blocker: MainWindowCommandBlocker::default(),
            pending_main_window_commands: PendingMainWindowCommandQueue::default(),
        }
    }
}
