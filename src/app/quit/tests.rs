//! Quit decisions through real windowless application and confirmation content.
//!
//! Fixtures use in-memory timer state and injected hotkey failure; no hooks,
//! native windows, saved configuration or file dialogs are opened. Saves are
//! declined, or made unavailable by removing the main content before its reply.

use crate::{
    app::{LiveSplitOne, tests::bootstrap},
    auto_splitter_catalog::PreparationGate,
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    window_commands::MainWindowWorkflow,
    windows::MAIN_WINDOW_KEY,
};
use livesplit_core::{Lang, hotkey};
use livesplit_gui::{
    Application, FontContext, PendingQuit, PopupCommandQueue, QuitDecision, QuitReason,
    QuitResponse, WindowKey,
    accesskit::{Action, ActionRequest, Role, TreeId},
    dispatch_accessibility_action,
    skia_safe::FontMgr,
};

// Logical test bounds fit the real confirmation footer in every language; no
// surface or native size negotiation participates in these decision tests.
const WIDTH: f32 = 520.0;
const HEIGHT: f32 = 360.0;

#[track_caller]
fn application(lang: Lang) -> LiveSplitOne {
    let mut app = LiveSplitOne::new(
        bootstrap(lang, None),
        PreparationGate::new(),
        PopupCommandQueue::new().producer(),
        |_, _| Err(hotkey::Error::AlreadyRegistered),
    );
    let warning = *app.dialogs.keys().next().unwrap();
    app.close_window(warning);
    app.main_window
        .as_ref()
        .unwrap()
        .shared_timer()
        .write()
        .unwrap()
        .mark_as_unmodified();
    app
}

#[track_caller]
fn dirty_splits(app: &LiveSplitOne) {
    let timer = app.main_window.as_ref().unwrap().shared_timer();
    let mut timer = timer.write().unwrap();
    let mut run = timer.run().clone();
    run.set_game_name("fixture.unsaved-game");
    run.mark_as_modified();
    timer.set_run(run).unwrap();
    assert!(timer.run().has_been_modified());
}

#[track_caller]
fn pending(response: QuitResponse) -> PendingQuit {
    let QuitResponse::Deferred(pending) = response else {
        panic!("unsaved splits must defer the quit decision");
    };
    assert_eq!(pending.decision(), None);
    pending
}

#[track_caller]
fn question(app: &LiveSplitOne) -> WindowKey {
    assert_eq!(app.dialogs.len(), 1);
    *app.dialogs.keys().next().unwrap()
}

#[track_caller]
fn respond(app: &mut LiveSplitOne, fonts: &FontContext, label: Label) {
    let dialog = question(app);
    let lang = app.ui_state.effective_language();
    let (tree, paths) = app
        .window_mut(dialog)
        .unwrap()
        .accessibility_tree("fixture", fonts, WIDTH, HEIGHT)
        .unwrap()
        .into_parts();
    let button = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some(resolve(label, lang)))
        .unwrap()
        .0;
    assert!(dispatch_accessibility_action(
        app,
        dialog,
        &paths[&button],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: button,
            data: None
        },
    ));
}

#[test]
fn clean_quit_and_main_window_close_keep_existing_owner_cleanup() {
    for reason in [QuitReason::WindowClose, QuitReason::Application] {
        let mut app = application(Lang::English);
        assert!(matches!(
            app.on_quit_requested(reason),
            QuitResponse::Allowed
        ));
        assert!(app.windows().is_empty());
        assert!(matches!(
            app.on_quit_requested(reason),
            QuitResponse::Allowed
        ));
    }

    let mut app = application(Lang::English);
    assert!(!app.on_window_close_requested(MAIN_WINDOW_KEY));
    assert!(app.windows().is_empty());
    app.on_window_closed(MAIN_WINDOW_KEY);
    assert!(app.windows().is_empty());
}

#[test]
fn repeated_quits_share_a_question_and_cancellation_allows_a_fresh_retry() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        dirty_splits(&app);
        let first = pending(app.on_quit_requested(QuitReason::Application));
        let dialog = question(&app);
        let second = pending(app.on_quit_requested(QuitReason::WindowClose));
        app.begin_main_window_workflow(MainWindowWorkflow::Exit);
        assert_eq!(question(&app), dialog);

        respond(&mut app, &fonts, Label::Cancel);
        assert_eq!(first.decision(), Some(QuitDecision::Cancelled));
        assert_eq!(second.decision(), Some(QuitDecision::Cancelled));
        assert!(app.has_window(MAIN_WINDOW_KEY));

        let retry = pending(app.on_quit_requested(QuitReason::Application));
        assert_ne!(question(&app), dialog);
        respond(&mut app, &fonts, Label::No);
        assert_eq!(retry.decision(), Some(QuitDecision::Allowed));
        assert_eq!(first.decision(), Some(QuitDecision::Cancelled));
        assert!(app.windows().is_empty());
        assert!(app.window_owner.is_empty() && app.owned_windows.is_empty());
    }
}

#[test]
fn native_dialog_dismissal_and_owner_teardown_cancel_pending_quits() {
    let mut app = application(Lang::English);
    dirty_splits(&app);
    let dismissed = pending(app.on_quit_requested(QuitReason::Application));
    let dialog = question(&app);
    assert!(app.on_window_close_requested(dialog));
    app.on_window_closed(dialog);
    assert_eq!(dismissed.decision(), Some(QuitDecision::Cancelled));
    assert!(app.has_window(MAIN_WINDOW_KEY));

    let abandoned = pending(app.on_quit_requested(QuitReason::Application));
    drop(app);
    assert_eq!(abandoned.decision(), Some(QuitDecision::Cancelled));
}

#[test]
fn quitting_stays_pending_across_splits_and_layout_questions() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        dirty_splits(&app);
        app.shared_layout.open_editor();
        app.shared_layout.mark_editor_modified();
        app.shared_layout.close_editor_and_commit();
        assert!(app.shared_layout.is_modified());
        let pending = pending(app.on_quit_requested(QuitReason::Application));
        let splits_question = question(&app);

        respond(&mut app, &fonts, Label::No);
        assert_eq!(pending.decision(), None);
        let layout_question = question(&app);
        assert_ne!(layout_question, splits_question);
        assert_eq!(
            app.dialogs
                .get_mut(&layout_question)
                .unwrap()
                .definition(None)
                .attributes
                .title,
            resolve(Label::SaveLayoutQuestionTitle, lang),
        );

        respond(&mut app, &fonts, Label::No);
        assert_eq!(pending.decision(), Some(QuitDecision::Allowed));
        assert!(app.windows().is_empty());
    }
}

#[test]
fn an_unavailable_save_never_authorizes_native_termination() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Lang::English);
    dirty_splits(&app);
    let pending = pending(app.on_quit_requested(QuitReason::Application));

    // The existing workflow adapter reports unsuccessful saves when main
    // content is absent. This exercises its failure return without reaching a
    // file chooser or persisted preferences, just as other workflow tests do.
    app.main_window = None;
    respond(&mut app, &fonts, Label::Yes);
    assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
}
