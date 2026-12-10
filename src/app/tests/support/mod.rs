//! Shared windowless application fixtures and localized dialog activation.
//!
//! These helpers create no native windows or hotkey hooks and never load user
//! preferences. Callers that exercise successful file activation must inject a
//! configuration whose persistence is disabled before starting their workflow.

pub mod windowless;

use crate::{
    app::{AppBootstrap, AppUiState, LiveSplitOne},
    integrations::auto_splitter_catalog::PreparationGate,
    layout::shared::SharedLayout,
    localization::{AutomaticLanguage, Label, resolve},
    storage::{
        config::{Config, SharedConfig},
        documents::default_run,
    },
    timer::commands::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
};
use livesplit_core::{Lang, Layout, Timer, hotkey};
use livesplit_gui::{
    FontContext, PopupCommandQueue, WindowKey,
    accesskit::{Action, ActionRequest, Role, TreeId},
    dispatch_accessibility_action,
};
use std::path::PathBuf;

// Logical test bounds fit the real confirmation footer in every language; no
// surface or native size negotiation participates in these decision tests.
pub const WIDTH: f32 = 520.0;
const DIALOG_HEIGHT: f32 = 360.0;
/// Logical height used by editor scenarios that expose a full footer.
pub const EDITOR_HEIGHT: f32 = 700.0;

#[track_caller]
pub fn bootstrap(lang: Lang, config_recovery_path: Option<PathBuf>) -> AppBootstrap {
    let config = SharedConfig::default();
    let ui_state =
        config.read(|config| AppUiState::from_config(config, AutomaticLanguage::new(move || lang)));
    AppBootstrap {
        shared_layout: SharedLayout::new(
            Layout::default_layout(lang),
            config.read(Config::main_window_size),
        ),
        config,
        config_recovery_path,
        ui_state,
        timer: Timer::new(default_run(lang)).unwrap(),
        hotkey_blocker: MainWindowCommandBlocker::default(),
        pending_main_window_commands: PendingMainWindowCommandQueue::default(),
    }
}

#[track_caller]
pub fn application(lang: Lang) -> LiveSplitOne {
    application_with_popups(lang, &PopupCommandQueue::new())
}

#[track_caller]
pub fn application_with_popups(lang: Lang, popups: &PopupCommandQueue) -> LiveSplitOne {
    let mut app = LiveSplitOne::new(
        bootstrap(lang, None),
        PreparationGate::new(),
        popups.producer(),
        |_, _| Err(hotkey::Error::AlreadyRegistered),
    );

    let warning = app.windows.dialog_keys().next().unwrap();
    app.close_window(warning);
    app.windows
        .main()
        .unwrap()
        .shared_timer()
        .write()
        .unwrap()
        .mark_as_unmodified();
    app
}

#[track_caller]
pub fn dirty_splits(app: &LiveSplitOne) {
    let timer = app.windows.main().unwrap().shared_timer();
    let mut timer = timer.write().unwrap();
    let mut run = timer.run().clone();
    run.set_game_name("fixture.unsaved-game");
    run.mark_as_modified();
    timer.set_run(run).unwrap();
    assert!(timer.run().has_been_modified());
}

#[track_caller]
pub fn question(app: &LiveSplitOne) -> WindowKey {
    assert_eq!(app.windows.dialog_count(), 1);
    app.windows.dialog_keys().next().unwrap()
}

#[track_caller]
pub fn respond(app: &mut LiveSplitOne, fonts: &FontContext, label: Label) {
    activate_at_height(app, fonts, question(app), label, DIALOG_HEIGHT);
}

#[track_caller]
pub fn activate(app: &mut LiveSplitOne, fonts: &FontContext, key: WindowKey, label: Label) {
    activate_at_height(app, fonts, key, label, EDITOR_HEIGHT);
}

#[track_caller]
fn activate_at_height(
    app: &mut LiveSplitOne,
    fonts: &FontContext,
    key: WindowKey,
    label: Label,
    height: f32,
) {
    let language = app.ui_state.effective_language();
    let (tree, paths) = app
        .windows
        .get_mut(key)
        .expect("the test opened the requested window")
        .accessibility_tree("fixture", fonts, WIDTH, height)
        .expect("the real window lays out without a native surface")
        .into_parts();
    let button = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(label, language))
        })
        .expect("the window contains the localized footer action")
        .0;
    assert!(dispatch_accessibility_action(
        app,
        key,
        &paths[&button],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: button,
            data: None,
        },
    ));
}
