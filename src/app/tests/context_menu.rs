//! Timer context-menu selections across changes to the run or file history.
//!
//! Build the real menu and deliver its result without opening a native window.
//! File-history fixtures intercept preference writes and only inspect the open
//! command, so no documents are read or written.

use crate::{
    app::{LiveSplitOne, tests::support::application},
    application_menu::Command,
    config::Config,
    document::Kind,
    window_commands::MainWindowCommand,
};
use livesplit_core::Lang;
use livesplit_gui::Application;
use std::path::PathBuf;

#[test]
fn context_menu_comparison_follows_the_displayed_name_after_a_run_edit() {
    let mut app = application(Lang::English);
    let main = app.main_window.as_mut().unwrap();
    let timer = main.shared_timer();
    let original = main.current_run();
    let wanted = original.comparisons().nth(1).unwrap().to_owned();
    let old = main.capture_context_menu_item(Command::SetComparison(1));

    let mut edited = original.clone();
    edited.add_custom_comparison("fixture.inserted").unwrap();
    assert_ne!(edited.comparisons().nth(1).unwrap(), wanted);
    main.replace_run(edited).unwrap();
    main.apply_popup_result(&old).unwrap();
    app.take_global_redraw_request();
    assert_eq!(timer.read().unwrap().current_comparison(), wanted);

    // Removing the captured comparison must not select its replacement.
    let main = app.main_window.as_mut().unwrap();
    let removed = main.capture_context_menu_item(Command::SetComparison(1));
    let mut replacement = original;
    replacement
        .add_custom_comparison("fixture.replacement")
        .unwrap();
    main.replace_run(replacement).unwrap();
    main.apply_popup_result(&removed).unwrap();
    app.take_global_redraw_request();
    assert_eq!(timer.read().unwrap().current_comparison(), wanted);
}

#[track_caller]
fn remember(app: &LiveSplitOne, kind: Kind, path: PathBuf) {
    let timer = app.main_window.as_ref().unwrap().shared_timer();
    app.config.update(|config| {
        config.set_test_writer(|_| {});
        match kind {
            Kind::Splits => config.record_splits_save(path, &timer.read().unwrap()),
            Kind::Layout => config.record_layout_save(path, config.main_window_size()),
        }
    });
}

#[test]
fn context_menu_file_follows_its_displayed_path_and_ignores_forgotten_files() {
    for (kind, command) in [
        (Kind::Splits, Command::OpenKnownSplits(0)),
        (Kind::Layout, Command::OpenKnownLayout(0)),
    ] {
        let mut app = application(Lang::English);
        let suffix = kind.native_extension();
        let original = PathBuf::from(format!("b.{suffix}"));
        let inserted = PathBuf::from(format!("a.{suffix}"));
        remember(&app, kind, original.clone());
        let old = app
            .main_window
            .as_mut()
            .unwrap()
            .capture_context_menu_item(command);
        remember(&app, kind, inserted);

        let main = app.main_window.as_mut().unwrap();
        let update = main.apply_popup_result(&old).unwrap();
        assert!(
            matches!(update.message, Some(MainWindowCommand::OpenKnown(actual_kind, path))
            if actual_kind == kind && path == original)
        );

        let removed = main.capture_context_menu_item(command);
        app.config
            .update(|config| *config = Config::session_defaults_for_test());
        remember(&app, kind, original);
        let update = app
            .main_window
            .as_mut()
            .unwrap()
            .apply_popup_result(&removed)
            .unwrap();
        assert!(update.message.is_none());
    }
}

#[test]
fn context_menu_result_belongs_to_one_opening_and_can_be_selected_once() {
    let mut app = application(Lang::English);
    let main = app.main_window.as_mut().unwrap();
    let old = main.capture_context_menu_item(Command::Settings);
    let current = main.capture_context_menu_item(Command::About);
    assert!(main.apply_popup_result(&old).is_none());
    assert!(main.apply_popup_result(&current).unwrap().message.is_some());
    assert!(main.apply_popup_result(&current).is_none());
}
