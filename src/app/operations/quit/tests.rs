//! Quit decisions through real windowless application and confirmation content.
//!
//! Fixtures use in-memory timer state and injected hotkey failure; no hooks,
//! native windows, saved configuration or file dialogs are opened. Saves are
//! declined, or made unavailable by removing the main content before its reply.

use crate::{
    app::tests::support::{application, dirty_splits, question, respond},
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    ui::windows::MAIN_WINDOW_KEY,
    workflows::save_before_action::MainWindowWorkflow,
};
use livesplit_core::Lang;
use livesplit_gui::{
    Application, FontContext, PendingQuit, QuitDecision, QuitReason, QuitResponse,
    graphics::text::FontMgr,
};
use std::assert_matches;

#[track_caller]
fn pending(response: QuitResponse) -> PendingQuit {
    let QuitResponse::Deferred(pending) = response else {
        panic!("unsaved splits must defer the quit decision");
    };
    assert_eq!(pending.decision(), None);
    pending
}

#[test]
fn clean_quit_and_main_window_close_keep_existing_owner_cleanup() {
    for reason in [QuitReason::WindowClose, QuitReason::Application] {
        let mut app = application(Lang::English);
        assert_matches!(app.on_quit_requested(reason), QuitResponse::Allowed);
        assert!(app.windows().is_empty());
        assert_matches!(app.on_quit_requested(reason), QuitResponse::Allowed);
    }

    let mut app = application(Lang::English);
    assert!(!app.on_window_close_requested(MAIN_WINDOW_KEY));
    assert!(app.windows().is_empty());
    app.on_window_closed(MAIN_WINDOW_KEY);
    assert!(app.windows().is_empty());
}

#[test]
fn clean_restart_is_ready_after_shutdown() {
    let mut app = application(Lang::English);
    let after_shutdown = app.pending.restart.clone();
    app.request_restart();
    assert!(app.windows().is_empty());
    drop(app);
    assert!(after_shutdown.take_approved());
    assert!(!after_shutdown.take_approved());
}

#[test]
fn cancelling_a_split_row_preview_restores_the_timer_size_and_allows_quit() {
    use crate::ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        windows::MainWindow,
    };
    use livesplit_core::settings::Value;
    use livesplit_gui::{WindowPresentation, dpi::PhysicalSize, graphics::surfaces};

    const SCALE: f64 = 1.25;
    const ORIGINAL: PhysicalSize<u32> = PhysicalSize::new(375, 625);
    // In the default layout, Splits follows Title. Total Rows follows Background
    // in the component's settings, the same order exposed to the editor.
    const SPLITS: usize = 1;
    const TOTAL_ROWS: usize = 1;

    let mut app = application(Lang::English);
    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul(ORIGINAL.into()).unwrap();
    let mut size = ORIGINAL;
    let main = app.main_window.as_mut().unwrap();
    main.resized(size.to_logical(SCALE), SCALE);
    let mut render = |main: &mut MainWindow, size: PhysicalSize<u32>| {
        let logical = size.to_logical::<f32>(SCALE);
        main.render(
            surface.canvas(),
            &fonts,
            logical.width,
            logical.height,
            Default::default(),
        )
    };
    assert!(render(main, size).unwrap().is_none());

    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::LayoutEditor));
    for rows in [17, 16] {
        app.shared_layout
            .try_with_editor_mut(|editor| {
                editor.select(SPLITS);
                editor.set_component_settings_value(TOTAL_ROWS, Value::UInt(rows));
            })
            .unwrap();
        app.shared_layout.mark_editor_modified();

        // The window system acknowledges each request in whole physical pixels.
        // Feed those actual dimensions into the next frame as the runner does.
        let main = app.main_window.as_mut().unwrap();
        let requested = render(main, size).unwrap().unwrap();
        size = requested.to_physical(SCALE);
        main.resized(size.to_logical(SCALE), SCALE);
        if rows == 17 {
            assert!(size.height > ORIGINAL.height);
        }
    }

    app.close_layout_editor(false);
    assert!(
        render(app.main_window.as_mut().unwrap(), size)
            .unwrap()
            .is_none()
    );
    assert_eq!(size, ORIGINAL);
    assert_matches!(
        app.on_quit_requested(QuitReason::Application),
        QuitResponse::Allowed
    );
}

#[test]
fn main_window_close_preserves_unsaved_splits_and_can_be_cancelled() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        dirty_splits(&app);
        assert!(!app.on_window_close_requested(MAIN_WINDOW_KEY));
        question(&app);
        respond(&mut app, &fonts, Label::Cancel);
        assert!(app.has_window(MAIN_WINDOW_KEY));
        assert!(app.dialogs.is_empty());

        assert!(
            app.main_window
                .as_ref()
                .unwrap()
                .shared_timer()
                .read()
                .unwrap()
                .run()
                .has_been_modified(),
        );

        assert!(!app.on_window_close_requested(MAIN_WINDOW_KEY));
        respond(&mut app, &fonts, Label::No);
        assert!(app.windows().is_empty());
    }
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
        assert!(app.ownership.is_empty());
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
    app.request_restart();
    let pending = pending(app.on_quit_requested(QuitReason::Application));

    // The existing workflow adapter reports unsuccessful saves when main
    // content is absent. This exercises its failure return without reaching a
    // file chooser or persisted preferences, just as other workflow tests do.
    app.main_window = None;
    respond(&mut app, &fonts, Label::Yes);
    assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
    assert!(!app.pending.restart.take_approved());
}

#[test]
fn a_finish_while_quit_waits_for_a_layout_decision_keeps_the_attempt() {
    use crate::app::operations::documents::tests::modify_layout;
    use livesplit_core::{TimerPhase, event::CommandSink};

    let lang = Lang::Dutch;
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(lang);
    modify_layout(&app);
    let window = app.main_window.as_ref().unwrap();
    let timer = window.shared_timer();
    let auto_splitter = window.auto_splitter_command_sink();
    drop(auto_splitter.start());
    let quit = pending(app.on_quit_requested(QuitReason::Application));
    respond(&mut app, &fonts, Label::No); // Skip saving the unfinished attempt.
    let layout = question(&app);
    assert_eq!(
        app.dialogs.get_mut(&layout).unwrap().definition(None).title,
        resolve(Label::SaveLayoutQuestionTitle, lang)
    );

    drop(auto_splitter.split());
    respond(&mut app, &fonts, Label::No);
    assert_eq!(quit.decision(), None);
    let times = question(&app);
    assert_eq!(
        app.dialogs.get_mut(&times).unwrap().definition(None).title,
        resolve(Label::UpdateTimesQuestionTitle, lang)
    );
    respond(&mut app, &fonts, Label::Cancel);
    assert_eq!(quit.decision(), Some(QuitDecision::Cancelled));
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
}

#[test]
fn quit_rechecks_a_pause_after_saving_but_allows_live_clock_updates() {
    use crate::{
        app::operations::documents::tests::{application, modify_layout, write_run},
        storage::documents::Kind,
    };
    use livesplit_core::{TimeSpan, event::CommandSink};

    let lang = Lang::French;
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("current.lss");
    for pause in [false, true] {
        write_run(&path, "Current");
        let mut app = application(lang);
        app.open_document(Kind::Splits, path.clone());
        modify_layout(&app);
        let window = app.main_window.as_ref().unwrap();
        let auto_splitter = window.auto_splitter_command_sink();
        let timer = window.shared_timer();
        drop(auto_splitter.start());
        let quit = pending(app.on_quit_requested(QuitReason::Application));
        respond(&mut app, &fonts, Label::Yes);
        assert!(!timer.read().unwrap().run().has_been_modified());

        drop(auto_splitter.set_game_time(TimeSpan::from_seconds(1.0)));
        drop(auto_splitter.set_custom_variable("display".into(), "updated".into()));
        if pause {
            drop(auto_splitter.pause());
        }
        respond(&mut app, &fonts, Label::No);

        if pause {
            assert_eq!(quit.decision(), None);
            let splits = question(&app);
            assert_eq!(
                app.dialogs.get_mut(&splits).unwrap().definition(None).title,
                resolve(Label::SaveSplitsQuestionTitle, lang)
            );
            respond(&mut app, &fonts, Label::Cancel);
            assert_eq!(quit.decision(), Some(QuitDecision::Cancelled));
        } else {
            assert_eq!(quit.decision(), Some(QuitDecision::Allowed));
        }
    }
}

#[test]
fn quit_offers_to_save_new_auto_splitter_data_without_accepting_a_declined_pb() {
    use crate::{
        app::operations::documents::tests::{application, modify_layout, write_layout},
        storage::documents::{Kind, RunFile, default_run},
    };
    use livesplit_core::{StoredAutoSplitterSettings, event::CommandSink, run::saver::livesplit};
    use std::fs;

    let lang = Lang::French;
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let splits = dir.path().join("current.lss");
    let layout = dir.path().join("current.ls1l");
    for change_variable in [false, true] {
        let mut run = default_run(lang);
        run.metadata_mut()
            .custom_variable_mut("route")
            .permanent()
            .set_value("old");
        let mut bytes = String::new();
        livesplit::save_run(&run, &mut bytes).unwrap();
        fs::write(&splits, bytes).unwrap();
        write_layout(&layout);
        let mut app = application(lang);
        app.open_document(Kind::Splits, splits.clone());
        app.open_document(Kind::Layout, layout.clone());
        modify_layout(&app);
        let sink = app
            .main_window
            .as_ref()
            .unwrap()
            .auto_splitter_command_sink();
        drop(sink.start());
        drop(sink.split());
        let quit = pending(app.on_quit_requested(QuitReason::Application));
        respond(&mut app, &fonts, Label::No); // Discard this PB.
        respond(&mut app, &fonts, Label::Yes); // Save the outgoing splits.

        let mut settings = StoredAutoSplitterSettings::new();
        settings.set_script_path(Some("fixture.wasm"));
        if change_variable {
            drop(sink.set_custom_variable("route".into(), "new".into()));
        } else {
            drop(sink.set_auto_splitter_settings(settings.clone()));
        }
        respond(&mut app, &fonts, Label::Yes); // Save the layout.
        assert_eq!(quit.decision(), None);
        let key = question(&app);
        assert_eq!(
            app.dialogs.get_mut(&key).unwrap().definition(None).title,
            resolve(Label::SaveSplitsQuestionTitle, lang)
        );
        respond(&mut app, &fonts, Label::Yes);
        assert_eq!(quit.decision(), Some(QuitDecision::Allowed));

        let disk = RunFile::read(splits.clone(), lang).unwrap().into_parts().0;
        assert!(
            disk.segment(0)
                .personal_best_split_time()
                .real_time
                .is_none()
        );
        if change_variable {
            assert_eq!(disk.metadata().custom_variable_value("route"), Some("new"));
        } else {
            assert_eq!(disk.stored_auto_splitter_settings().unwrap(), settings);
        }
    }
}

#[test]
fn a_splits_confirmation_acknowledges_only_the_settings_in_its_write() {
    use crate::{
        app::operations::documents::tests::{application, write_run},
        storage::documents::{Kind, RunFile},
    };
    use livesplit_core::{StoredAutoSplitterSettings, event::CommandSink};

    let lang = Lang::Dutch;
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("current.lss");
    for during_write in [false, true] {
        write_run(&path, "Current");
        let mut app = application(lang);
        app.open_document(Kind::Splits, path.clone());
        let sink = app
            .main_window
            .as_ref()
            .unwrap()
            .auto_splitter_command_sink();
        drop(sink.start());
        drop(sink.split());
        let quit = pending(app.on_quit_requested(QuitReason::Application));
        respond(&mut app, &fonts, Label::No);

        let mut settings = StoredAutoSplitterSettings::new();
        settings.set_script_path(Some("new.wasm"));
        let change = move || drop(sink.set_auto_splitter_settings(settings.clone()));
        if during_write {
            // This runs after file replacement. The retry writes the same
            // value again, which must allow the confirmation to finish.
            app.config
                .update(|config| config.set_test_writer(move |_| change()));
        } else {
            change();
        }
        respond(&mut app, &fonts, Label::Yes);
        if during_write {
            let key = question(&app);
            assert_eq!(
                app.dialogs.get_mut(&key).unwrap().definition(None).title,
                resolve(Label::SaveSplitsQuestionTitle, lang)
            );
            respond(&mut app, &fonts, Label::Yes);
        }
        assert_eq!(quit.decision(), Some(QuitDecision::Allowed));
        let run = RunFile::read(path.clone(), lang).unwrap().into_parts().0;
        assert_eq!(
            run.stored_auto_splitter_settings().unwrap().script_path(),
            Some("new.wasm")
        );
        assert!(
            run.segment(0)
                .personal_best_split_time()
                .real_time
                .is_none()
        );
    }
}

#[test]
fn declining_newer_splits_reopens_only_a_layout_that_changed_again() {
    use crate::app::operations::documents::tests::{application, modify_layout};
    use livesplit_core::{StoredAutoSplitterSettings, event::CommandSink};

    let lang = Lang::Dutch;
    let fonts = FontContext::new(FontMgr::new());
    for edit_layout_again in [false, true] {
        let mut app = application(lang);
        modify_layout(&app);
        let sink = app
            .main_window
            .as_ref()
            .unwrap()
            .auto_splitter_command_sink();
        let quit = pending(app.on_quit_requested(QuitReason::Application));
        let mut settings = StoredAutoSplitterSettings::new();
        settings.set_script_path(Some("first.wasm"));
        drop(sink.set_auto_splitter_settings(settings.clone()));
        respond(&mut app, &fonts, Label::No); // Discard the layout.
        let key = question(&app);
        assert_eq!(
            app.dialogs.get_mut(&key).unwrap().definition(None).title,
            resolve(Label::SaveSplitsQuestionTitle, lang)
        );

        // A value can keep changing while the runner is trying to discard it.
        // No must still finish the workflow when there is no new layout edit.
        settings.set_script_path(Some("second.wasm"));
        drop(sink.set_auto_splitter_settings(settings));
        if edit_layout_again {
            modify_layout(&app);
        }
        respond(&mut app, &fonts, Label::No);
        if edit_layout_again {
            let key = question(&app);
            assert_eq!(
                app.dialogs.get_mut(&key).unwrap().definition(None).title,
                resolve(Label::SaveLayoutQuestionTitle, lang)
            );
            respond(&mut app, &fonts, Label::No);
        }
        assert_eq!(quit.decision(), Some(QuitDecision::Allowed));
    }
}
