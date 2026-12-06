//! Connects timer window events and Settings actions to keyboard routing.
//!
//! [`Keyboard`] owns the timer's keyboard command input: native hotkey
//! registration, the gated command handle it feeds, the suspension gate and
//! the modifier state used to translate focused key presses. Native activation
//! and hook ownership stay in the platform facility; modal suspension applies
//! only to the keyboard producer's timer command handle.

use crate::{
    localization::{
        Label,
        hotkeys::{access_help, required_permission},
    },
    platform::hotkeys::{self, PermissionHelp, Routing},
    storage::config::{Config, SharedConfig},
    timer::{
        commands::{MainWindowCommandBlocker, MainWindowCommandSink},
        hotkeys::{self as hotkey, HotkeyDisplayResolver},
    },
    ui::{commands::MainWindowCommand, windows::main::MainWindow},
};
use livesplit_core::{
    HotkeyConfig, HotkeySystem,
    hotkey::{Error as HotkeyError, Result as HotkeyResult},
};
use livesplit_gui::{
    diagnostics,
    input::{KeyEvent, ModifiersState},
    widgets::Update,
};

/// The timer's keyboard command input, global and focused.
///
/// Field order is teardown order, and matches the order these had as separate
/// MainWindow fields.
pub struct Keyboard {
    // The command handle every hotkey dispatches through. It is gated by
    // `blocker`, so a callback queued before suspension is still refused.
    sink: MainWindowCommandSink,
    blocker: MainWindowCommandBlocker,
    // Native registration is optional: unavailable hooks must never prevent the
    // timer, its controls or the editors from starting.
    routing: Routing<MainWindowCommandSink>,
    modifiers: ModifiersState,
}

impl Keyboard {
    /// Gate `commands` behind `blocker` and register the saved `bindings`.
    /// Failing to register returns the error next to a keyboard that still
    /// handles focused keys and can retry from Settings.
    pub fn new(
        commands: &MainWindowCommandSink,
        blocker: MainWindowCommandBlocker,
        bindings: HotkeyConfig,
        initialize: impl FnOnce(
            MainWindowCommandSink,
            HotkeyConfig,
        ) -> HotkeyResult<HotkeySystem<MainWindowCommandSink>>,
    ) -> (Self, Option<HotkeyError>) {
        let sink = commands.with_hotkey_blocker(blocker.clone());
        let (system, error) = match initialize(sink.clone(), bindings) {
            Ok(system) => (Some(system), None),
            Err(error) => (None, Some(error)),
        };

        let keyboard = Self {
            sink,
            blocker,
            routing: Routing::new(system),
            modifiers: ModifiersState::default(),
        };

        (keyboard, error)
    }

    pub fn set_application_active(&mut self, active: bool) {
        self.routing
            .set_application_active(active, self.blocker.is_blocked());
    }

    /// Match auxiliary-window/topmost suspension. Registration is changed only
    /// on transitions, while the producer gate also catches in-flight callbacks
    /// if unregistering fails or a callback was queued before suspension.
    pub fn set_suspended(&mut self, suspended: bool) {
        if self.blocker.is_blocked() == suspended {
            return;
        }

        self.blocker.set_blocked(suspended);
        self.routing.sync_registration(suspended);
    }

    pub fn set_modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// Dispatch a key pressed while the timer has focus. Returns whether a
    /// binding ran.
    pub fn handle_focused(&mut self, event: &KeyEvent, config: &SharedConfig) -> bool {
        if !self.routing.accepts_focused_key(self.blocker.is_blocked()) {
            return false;
        }
        let Some(key) = hotkey::hotkey_from_key_event(event, self.modifiers) else {
            return false;
        };
        let bindings = self.routing.bindings(|| config.read(Config::hotkeys));
        hotkey::dispatch_binding(bindings, key, &self.sink)
    }

    /// Supply initialization explicitly so unavailable native hooks can be tested
    /// without creating registrations or depending on desktop permissions.
    fn configure_with(
        &mut self,
        config: HotkeyConfig,
        initialize: impl FnOnce(
            MainWindowCommandSink,
            HotkeyConfig,
        ) -> HotkeyResult<HotkeySystem<MainWindowCommandSink>>,
    ) -> HotkeyResult<()> {
        self.routing
            .configure(config, self.blocker.is_blocked(), |bindings| {
                initialize(self.sink.clone(), bindings)
            })
    }

    /// Opening Settings is an explicit observation boundary, never a frame query.
    pub fn permission_help(&self) -> Option<Label> {
        if self.routing.has_hook() {
            None
        } else {
            hotkeys::settings_help().map(permission_help_label)
        }
    }

    /// The OS prompt runs without holding the hook mutex. Keep saved bindings
    /// separate from Settings drafts, and retain ordinary editor suspension.
    fn request_access_with(
        &mut self,
        saved: &SharedConfig,
        request: impl FnOnce() -> HotkeyResult<()>,
        initialize: impl FnOnce(
            MainWindowCommandSink,
            HotkeyConfig,
        ) -> HotkeyResult<HotkeySystem<MainWindowCommandSink>>,
    ) {
        if self.routing.has_hook() {
            return;
        }

        if let Err(error) = request() {
            diagnostics::report(format_args!(
                "Global hotkey permission request did not grant access: {error}"
            ));
            return;
        }

        let config = saved.read(Config::hotkeys);

        // There is no working hook to reconfigure, so this path can only fail
        // initialization, already diagnosed by the ordinary retry policy.
        if let Err(error) = self.configure_with(config, initialize) {
            diagnostics::report(format_args!("Cannot retry global hotkeys: {error}"));
        }
    }

    pub fn display_resolver(&self) -> HotkeyDisplayResolver {
        HotkeyDisplayResolver::new(self.routing.display_hook())
    }
}

/// A missing grant with its own text gets that guidance. Any other state gets
/// the generic retry guidance, as if the backend had named no grant at all.
fn permission_help_label(help: PermissionHelp) -> Label {
    match help {
        PermissionHelp::Required(permission) => required_permission(permission),
        PermissionHelp::Retry => None,
    }
    .unwrap_or_else(|| access_help(None))
}

impl MainWindow {
    pub fn set_application_active(&mut self, active: bool) {
        self.keyboard.set_application_active(active);
    }

    /// Suspend global and focused hotkeys while another window owns input.
    pub fn set_hotkeys_suspended(&mut self, suspended: bool) {
        self.keyboard.set_suspended(suspended);
    }

    pub fn handle_focused_timer_hotkey(&mut self, event: &KeyEvent) -> Update<MainWindowCommand> {
        Update::redraw_if(self.keyboard.handle_focused(event, &self.config))
    }

    /// Errors are the hotkey library's own diagnostics. Settings shows them
    /// verbatim under a localized title and keeps the previous bindings saved.
    pub fn apply_hotkey_config(&mut self, config: HotkeyConfig) -> HotkeyResult<()> {
        self.keyboard
            .configure_with(config, HotkeySystem::with_config)
    }

    pub fn hotkey_permission_help(&self) -> Option<Label> {
        self.keyboard.permission_help()
    }

    /// Request access from an explicit Settings action, then retry saved bindings.
    /// Missing grants remain diagnostic-only; the editor keeps its drafts.
    pub fn request_hotkey_access(&mut self) {
        self.keyboard.request_access_with(
            &self.config,
            hotkeys::request,
            HotkeySystem::with_config,
        );
    }

    pub fn hotkey_display_resolver(&self) -> HotkeyDisplayResolver {
        self.keyboard.display_resolver()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        integrations::auto_splitter_catalog::PreparationGate,
        layout::shared::SharedLayout,
        localization::{AutomaticLanguage, Label, LiveLanguage},
        platform::hotkeys::PermissionHelp,
        storage::{
            config::{Config, SharedConfig},
            documents::default_run,
        },
        timer::commands::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
        ui::{
            menu::model::Command,
            windows::{
                WindowWidget,
                main::{MainWindow, MainWindowLanguageInputs, hotkeys::permission_help_label},
            },
        },
    };

    use livesplit_core::{
        HotkeyConfig, Lang, Layout, Timer,
        hotkey::{Error, Hotkey, KeyCode, Permission},
    };

    use livesplit_gui::{PopupCommandQueue, widgets::Event};

    use std::cell::Cell;

    #[track_caller]
    fn main_without_hooks(config: SharedConfig) -> MainWindow {
        let (main, startup_error) = MainWindow::new(
            SharedLayout::new(Layout::default(), config.read(Config::main_window_size)),
            Timer::new(default_run(Lang::English)).unwrap(),
            config,
            MainWindowCommandBlocker::default(),
            PendingMainWindowCommandQueue::default(),
            PreparationGate::new(),
            MainWindowLanguageInputs {
                live: LiveLanguage::new(Lang::English).reader(),
                automatic: AutomaticLanguage::new(|| Lang::English),
            },
            &PopupCommandQueue::new().producer(),
            |_, _| Err(Error::AlreadyRegistered),
        );

        assert!(startup_error.is_some());
        main
    }

    #[test]
    fn switching_to_the_game_restores_hotkeys_without_a_menu_result() {
        let mut main = main_without_hooks(SharedConfig::default());

        for escape_returns_to_owner in [true, false] {
            main.set_application_active(true);
            main.handle_event(Event::WindowFocused(true));
            main.capture_context_menu_item(Command::Settings);
            main.handle_event(Event::WindowFocused(false));
            assert!(!main.keyboard.routing.wants_global_registration(false));

            // Escape may restore focus to the timer. Switching directly from
            // the menu has no further timer focus event at all.
            if escape_returns_to_owner {
                main.handle_event(Event::WindowFocused(true));
                main.handle_event(Event::WindowFocused(false));
            }

            main.set_application_active(false);
            assert!(main.keyboard.routing.wants_global_registration(false));
        }
    }

    #[test]
    fn unavailable_hotkeys_allow_settings_apply_and_retry_with_the_latest_bindings() {
        let mut main = main_without_hooks(SharedConfig::default());
        main.set_hotkeys_suspended(true);
        let mut attempts = 0;

        // Each explicit apply retries initialization with the edited bindings.
        // The caller must still get success so Settings can persist them and
        // unrelated preferences even when no native hook can be constructed.
        for key_code in [KeyCode::Numpad1, KeyCode::Numpad2] {
            let hotkey = Hotkey::from(key_code);

            let config = HotkeyConfig {
                split: Some(hotkey),
                ..HotkeyConfig::default()
            };

            let result = main.keyboard.configure_with(config, |_, received| {
                attempts += 1;
                assert_eq!(received.split, Some(hotkey));
                Err(Error::AlreadyRegistered)
            });

            assert!(result.is_ok());
            assert!(!main.keyboard.routing.has_hook());
            assert!(main.keyboard.blocker.is_blocked());
        }

        assert_eq!(attempts, 2);
        main.set_hotkeys_suspended(false);
        assert!(!main.keyboard.blocker.is_blocked());
    }

    #[test]
    fn explicit_permission_requests_preserve_suspension_and_saved_bindings() {
        let mut main = main_without_hooks(SharedConfig::default());
        main.set_hotkeys_suspended(true);

        main.keyboard.request_access_with(
            &main.config,
            || Err(Error::PermissionRequired(Permission::InputMonitoring)),
            |_, _| panic!("denied permission must not create a native hook"),
        );

        assert!(!main.keyboard.routing.has_hook());
        assert!(main.keyboard.blocker.is_blocked());
        let saved = main.config.read(Config::hotkeys);
        let attempts = Cell::new(0);

        main.keyboard.request_access_with(
            &main.config,
            || Ok(()),
            |_, config| {
                attempts.set(attempts.get() + 1);
                assert_eq!(config.split, saved.split);
                Err(Error::AlreadyRegistered)
            },
        );

        assert_eq!(attempts.get(), 1);
        assert!(!main.keyboard.routing.has_hook());
        assert!(main.keyboard.blocker.is_blocked());
        assert_eq!(main.config.read(Config::hotkeys).split, saved.split);
    }

    #[test]
    fn missing_grants_get_their_own_guidance_and_everything_else_offers_retry() {
        assert!(matches!(
            permission_help_label(PermissionHelp::Required(Permission::InputMonitoring)),
            Label::HotkeyInputMonitoringRequired
        ));

        assert!(matches!(
            permission_help_label(PermissionHelp::Required(Permission::Accessibility)),
            Label::HotkeyAccessibilityRequired
        ));

        assert!(matches!(
            permission_help_label(PermissionHelp::Retry),
            Label::HotkeyPermissionRetryHelp
        ));
    }
}
