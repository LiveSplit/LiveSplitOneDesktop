//! Timer context-menu selections across changes to the run or file history.
//!
//! Build the real menu and deliver its result without opening a native window.
//! File-history fixtures intercept preference writes and only inspect the open
//! command, so no documents are read or written.

use crate::{
    app::{LiveSplitOne, tests::support::application},
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    storage::{config::Config, documents::Kind},
    ui::{
        commands::MainWindowCommand,
        menu::model::Command,
        windows::{WindowContent, WindowWidget},
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    Application, FontContext, FrameRequest, WindowPresentation,
    accessibility::DOCUMENT_NODE_ID,
    accesskit::{Action, ActionRequest, HasPopup, Role, TreeId},
    graphics::text::FontMgr,
    widgets::Event,
};
use std::path::PathBuf;

#[test]
fn context_menu_comparison_follows_the_displayed_name_after_a_run_edit() {
    let mut app = application(Lang::English);
    let main = app.windows.main_mut().unwrap();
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
    let main = app.windows.main_mut().unwrap();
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
    let timer = app.windows.main().unwrap().shared_timer();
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
            .windows
            .main_mut()
            .unwrap()
            .capture_context_menu_item(command);
        remember(&app, kind, inserted);

        let main = app.windows.main_mut().unwrap();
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
            .windows
            .main_mut()
            .unwrap()
            .apply_popup_result(&removed)
            .unwrap();
        assert!(update.message.is_none());
    }
}

#[test]
fn context_menu_result_belongs_to_one_opening_and_can_be_selected_once() {
    let mut app = application(Lang::English);
    let main = app.windows.main_mut().unwrap();
    let old = main.capture_context_menu_item(Command::Settings);
    let current = main.capture_context_menu_item(Command::About);
    assert!(main.apply_popup_result(&old).is_none());
    assert!(main.apply_popup_result(&current).unwrap().message.is_some());
    assert!(main.apply_popup_result(&current).is_none());
}

#[test]
fn a_refused_publication_keeps_the_previous_opening_and_answers_a_queued_request() {
    let mut app = application(Lang::English);
    let main = app.windows.main_mut().unwrap();
    let retained = main.capture_context_menu_item(Command::About);

    // The popup was dismissed without a selection, so its opening remains
    // while an accessibility request queues another one.
    assert!(main.handle_context_menu_action(Action::Expand));
    assert!(main.frame_request().deadline.is_some());

    // Any publication attempt answers the queued request, even one the popup
    // queue refuses, and a refusal leaves the previous opening selectable.
    main.refuse_context_menu_publication();
    assert_eq!(main.frame_request(), FrameRequest::default());
    assert!(
        main.apply_popup_result(&retained)
            .unwrap()
            .message
            .is_some()
    );
    assert!(main.apply_popup_result(&retained).is_none());
}

#[test]
fn timer_surface_exposes_one_focused_context_menu_button() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        let main = app.windows.main_mut().unwrap();
        let (tree, paths) = main
            .accessibility_tree("fixture", &fonts, 300.0, 500.0)
            .unwrap()
            .into_parts();
        let doc = &tree
            .nodes
            .iter()
            .find(|(id, _)| *id == DOCUMENT_NODE_ID)
            .unwrap()
            .1;
        assert_eq!(doc.children(), &[tree.focus]);
        let button = &tree
            .nodes
            .iter()
            .find(|(id, _)| *id == tree.focus)
            .unwrap()
            .1;
        assert_eq!(paths.len(), 1);
        assert_eq!(button.role(), Role::Button);
        assert_eq!(button.label(), Some(resolve(Label::TimerMenu, lang)));
        assert_eq!(button.bounds(), doc.bounds());
        assert_eq!(button.has_popup(), Some(HasPopup::Menu));
        assert_eq!(button.is_expanded(), Some(false));
        assert!(button.children().is_empty());
        for action in [
            Action::Focus,
            Action::Click,
            Action::ShowContextMenu,
            Action::Expand,
            Action::Collapse,
        ] {
            assert!(button.supports_action(action));
        }

        let (resized, _) = main
            .accessibility_tree("fixture", &fonts, 450.0, 300.0)
            .unwrap()
            .into_parts();
        assert_eq!(resized.focus, tree.focus);
        assert_eq!(main.frame_request(), FrameRequest::default());
    }
}

#[test]
fn accessible_timer_menu_activation_wakes_once_and_cancels_on_focus_loss() {
    let mut app = application(Lang::English);
    let main = app.windows.main_mut().unwrap();
    let fonts = FontContext::new(FontMgr::new());
    let (tree, paths) = main
        .accessibility_tree("fixture", &fonts, 300.0, 500.0)
        .unwrap()
        .into_parts();
    let path = &paths[&tree.focus];
    for action in [Action::Click, Action::ShowContextMenu, Action::Expand] {
        let request = ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: tree.focus,
            data: None,
        };
        assert!(!main.handle_accessibility_action(&[], &request).needs_redraw);
        assert!(
            main.handle_accessibility_action(path, &request)
                .needs_redraw
        );
        let pending = main.frame_request();
        assert!(pending.deadline.is_some());
        assert!(!pending.animation);
        assert!(
            !main
                .handle_accessibility_action(path, &request)
                .needs_redraw
        );
        assert_eq!(main.frame_request(), pending);

        let collapse = ActionRequest {
            action: Action::Collapse,
            ..request.clone()
        };
        assert!(
            main.handle_accessibility_action(path, &collapse)
                .needs_redraw
        );
        assert_eq!(main.frame_request(), FrameRequest::default());
        assert!(
            !main
                .handle_accessibility_action(path, &collapse)
                .needs_redraw
        );

        assert!(
            main.handle_accessibility_action(path, &request)
                .needs_redraw
        );
        main.handle_event(Event::WindowFocused(false));
        assert_eq!(main.frame_request(), FrameRequest::default());
    }
}
