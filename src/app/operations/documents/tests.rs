//! Lifecycle document delivery through real windowless application workflows.
//!
//! Temporary files supply incoming content. The existing recovery write guard
//! prevents accepted paths from reaching persisted user preferences. No native
//! chooser, window, hotkey registration or network is involved.

use crate::{
    app::{
        LiveSplitOne,
        tests::support::{self, dirty_splits, question, respond},
    },
    localization::{Label, SUPPORTED_LANGUAGES, locale, resolve},
    storage::{
        config::{Config, appearance::ThemePreference},
        documents::{self as document, Kind, Prepared, default_run},
    },
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand, MessageDialogKind},
        document_errors,
        windows::{MAIN_WINDOW_KEY, SETTINGS_WINDOW_KEY, WindowContent},
    },
    workflows::save_before_action::SplitsSave,
};
use livesplit_core::{
    Lang, Layout, LayoutEditor, Run, TimerPhase,
    run::{LinkedLayout, saver::livesplit},
};
use livesplit_gui::{Application, FontContext, accesskit::Role, graphics::text::FontMgr};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
};

#[track_caller]
pub fn application(lang: Lang) -> LiveSplitOne {
    let app = support::application(lang);
    app.config
        .update(|config| *config = Config::session_defaults_for_test());
    app
}

#[track_caller]
pub fn write_run(path: &Path, game: &str) {
    write_linked_run(path, game, None);
}

#[track_caller]
pub fn write_linked_run(path: &Path, game: &str, link: Option<LinkedLayout>) {
    let mut run = default_run(Lang::English);
    run.set_game_name(game);
    run.set_linked_layout(link);
    let mut bytes = String::new();
    livesplit::save_run(&run, &mut bytes).unwrap();
    fs::write(path, bytes).unwrap();
}

#[track_caller]
pub fn write_layout(path: &Path) {
    let mut layout = Layout::default_layout(Lang::English);
    layout.components.truncate(1);
    let mut bytes = Vec::new();
    layout.settings().write_json(&mut bytes).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A supported language whose text differs from `lang`'s, for previews that
/// must be told apart from the configured language.
fn other_language(lang: Lang) -> Lang {
    if locale(lang) == locale(Lang::German) {
        Lang::Japanese
    } else {
        Lang::German
    }
}

#[track_caller]
pub fn game(app: &LiveSplitOne) -> String {
    app.windows
        .main()
        .unwrap()
        .current_run()
        .game_name()
        .to_owned()
}

#[test]
fn opening_a_layout_refreshes_an_open_editor_before_its_next_input() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("replacement.ls1l");
    write_layout(&path);
    let mut app = application(Lang::English);
    app.open_auxiliary_window(AuxiliaryWindow::LayoutEditor);
    let fonts = FontContext::new(FontMgr::new());
    #[track_caller]
    fn rows(app: &mut LiveSplitOne, fonts: &FontContext) -> usize {
        let editor = app.windows.layout_editor_mut().unwrap();
        let (tree, _) = editor
            .accessibility_tree("fixture", fonts, 500.0, 400.0)
            .unwrap()
            .into_parts();
        tree.nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::ListBoxOption)
            .count()
    }
    assert!(rows(&mut app, &fonts) > 1);
    app.open_document(Kind::Layout, path);
    assert_eq!(rows(&mut app, &fonts), 1);
}

#[test]
fn rejecting_an_empty_editor_run_preserves_the_timer_and_reports_its_language() {
    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        // Replacing the run reports in the configured language, not in a
        // Settings preview, so preview a different one to tell them apart.
        let preview = other_language(lang);
        app.set_ui_preferences(Some(preview), ThemePreference::Automatic);
        let window = app.windows.main_mut().unwrap();
        let previous = window.current_run();
        let error = window.replace_run(Run::new()).unwrap_err();
        assert_eq!(error, resolve(Label::EmptySplitsError, lang));
        assert_ne!(error, resolve(Label::EmptySplitsError, preview));
        assert_eq!(window.current_run(), previous);
    }
}

#[test]
fn rejected_opens_report_their_path_and_reason_in_the_live_language() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("empty.lss");
    let mut bytes = String::new();
    livesplit::save_run(&Run::new(), &mut bytes).unwrap();
    fs::write(&path, bytes).unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        // Opens report in the live interface language, so a Settings preview
        // that differs from the configured language must be the one shown.
        let preview = other_language(lang);
        app.set_ui_preferences(Some(preview), ThemePreference::Automatic);
        app.open_document(Kind::Splits, path.clone());

        let expected = format!(
            "{}: {}",
            path.display(),
            resolve(Label::EmptySplitsError, preview)
        );

        let key = question(&app);
        let dialog = app.windows.get_mut(key).unwrap();

        assert_eq!(
            dialog.definition(None).title,
            resolve(document_errors::open_failed_title(Kind::Splits), preview)
        );

        let (tree, _) = dialog
            .accessibility_tree("fixture", &fonts, 500.0, 360.0)
            .unwrap()
            .into_parts();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Label
                    && node.value() == Some(expected.as_str()))
        );
    }
}

#[test]
fn applying_an_editor_run_keeps_the_saved_names_until_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("known.lss");
    write_run(&path, "fixture.saved");
    let mut app = application(Lang::English);
    app.open_document(Kind::Splits, path.clone());

    let writes = Rc::new(Cell::new(0));
    app.config.update(|config| {
        let writes = writes.clone();
        config.set_test_writer(move |_| writes.set(writes.get() + 1));
    });
    let filed_as = |game, category| {
        app.config
            .read(|config| config.known_splits().eq([(game, category, path.as_path())]))
    };
    let window = app.windows.main_mut().unwrap();
    let mut edited = window.current_run();
    edited.set_game_name("fixture.edited");
    edited.set_category_name("fixture.category");
    window.replace_run(edited).unwrap();

    // The Open menu describes the file on disk throughout the edit.
    assert_eq!(writes.get(), 0);
    assert!(filed_as("fixture.saved", ""));
    assert!(window.save_splits(SplitsSave::Current).saved().is_some());
    assert_eq!(writes.get(), 1);
    assert!(filed_as("fixture.edited", "fixture.category"));
}

#[test]
fn document_changes_persist_the_final_paths_and_geometry_with_the_timer_unlocked() {
    let dir = tempfile::tempdir().unwrap();
    let splits = dir.path().join("run.lss");
    let layout = dir.path().join("layout.ls1l");
    let lang = Lang::English;
    write_layout(&layout);
    write_linked_run(
        &splits,
        "fixture.game",
        Some(LinkedLayout::Path(layout.to_str().unwrap().into())),
    );
    let mut app = application(lang);
    let window = app.windows.main_mut().unwrap();
    let timer = window.shared_timer();
    let writes = Rc::new(RefCell::new(Vec::new()));

    app.config.update(|config| {
        config.set_test_writer({
            let writes = writes.clone();
            move |config| {
                let _timer = timer
                    .try_write()
                    .expect("preference I/O must leave timer commands runnable");
                writes.borrow_mut().push((
                    config.current_splits_path(),
                    config.current_layout_path(),
                    config.main_window_size(),
                ));
            }
        })
    });

    let file = Prepared::read(splits.clone()).unwrap();
    assert!(window.apply_document(file).is_ok());
    assert_eq!(
        writes.take(),
        [(
            Some(splits.clone()),
            Some(layout.clone()),
            app.shared_layout.window_size()
        )]
    );

    window.new_layout();
    assert_eq!(
        writes.take(),
        [(Some(splits.clone()), None, app.shared_layout.window_size())]
    );
    let file = Prepared::read(layout.clone()).unwrap();
    assert!(window.apply_document(file).is_ok());
    assert_eq!(
        writes.take(),
        [(
            Some(splits),
            Some(layout.clone()),
            app.shared_layout.window_size()
        )]
    );

    window.new_splits();
    assert_eq!(
        writes.take(),
        [(None, Some(layout), app.shared_layout.window_size())]
    );
}

#[test]
fn saving_a_layout_publishes_its_link_only_after_the_file_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.ls1l");
    let lang = Lang::English;
    let mut app = application(lang);
    modify_layout(&app);
    let components = app.shared_layout.settings().components.len();
    let window = app.windows.main_mut().unwrap();
    let timer = window.shared_timer();
    let mut run = default_run(lang);
    run.set_linked_layout(Some(LinkedLayout::Default));
    timer.write().unwrap().set_run(run).unwrap();
    timer.write().unwrap().start().unwrap();
    let writes = Rc::new(Cell::new(0));
    app.config.update(|config| {
        config.set_test_writer({
            let writes = writes.clone();
            let path = path.clone();
            let timer = timer.clone();
            move |config| {
                assert_eq!(config.current_layout_path().as_ref(), Some(&path));
                let mut live = timer
                    .try_write()
                    .expect("a slow preference write must not delay the split");
                assert_eq!(
                    live.run().linked_layout(),
                    Some(&LinkedLayout::Path(path.to_str().unwrap().into()))
                );
                live.split().unwrap();
                writes.set(writes.get() + 1);
            }
        })
    });

    // A directory is an unwritable document destination on every backend.
    assert!(window.save_layout_to(dir.path().to_owned()).is_err());
    assert_eq!(writes.get(), 0);
    assert_eq!(
        timer.read().unwrap().run().linked_layout(),
        Some(&LinkedLayout::Default)
    );
    assert!(app.shared_layout.is_modified());
    assert_eq!(app.config.read(Config::current_layout_path), None);

    assert!(window.save_layout_to(path.clone()).is_ok());
    assert_eq!(writes.get(), 1);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
    assert!(!app.shared_layout.is_modified());
    let Prepared::Layout(file) = Prepared::read(path).unwrap() else {
        panic!("expected a saved layout")
    };
    assert_eq!(file.into_parts().0.settings().components.len(), components);
}

#[test]
fn overwriting_the_current_layout_preserves_the_runs_independent_link() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("current.ls1l");
    let lang = Lang::English;
    write_layout(&path);
    let mut app = application(lang);
    app.open_document(Kind::Layout, path.clone());

    // A run can refer to a missing file while the current layout is usable.
    // Save overwrites the displayed layout without rewriting that run's link.
    let linked = LinkedLayout::Path(dir.path().join("missing.ls1l").to_str().unwrap().into());
    let mut run = default_run(lang);
    run.set_linked_layout(Some(linked.clone()));
    let timer = app.windows.main().unwrap().shared_timer();
    timer.write().unwrap().set_run(run).unwrap();
    timer.write().unwrap().mark_as_unmodified();

    modify_layout(&app);
    assert!(
        app.windows
            .main_mut()
            .unwrap()
            .save_layout()
            .saved()
            .is_some()
    );
    assert_eq!(timer.read().unwrap().run().linked_layout(), Some(&linked));
    assert!(!timer.read().unwrap().run().has_been_modified());
    assert!(!app.shared_layout.is_modified());
    assert_eq!(app.config.read(Config::current_layout_path), Some(path));
}

#[test]
fn a_finish_during_layout_persistence_delays_an_incoming_run() {
    use livesplit_core::event::CommandSink;

    let lang = Lang::Dutch;
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let layout = dir.path().join("current.ls1l");
    let incoming = dir.path().join("incoming.lss");
    let current = dir.path().join("current.lss");
    write_layout(&layout);
    write_run(&current, "Current");
    write_linked_run(&incoming, "Incoming", Some(LinkedLayout::Default));
    let mut app = application(lang);
    app.open_document(Kind::Splits, current);
    app.open_document(Kind::Layout, layout);
    modify_layout(&app);
    let window = app.windows.main().unwrap();
    let auto_splitter = window.auto_splitter_command_sink();
    let timer = window.shared_timer();
    drop(auto_splitter.start());
    app.open_document(Kind::Splits, incoming);
    respond(&mut app, &fonts, Label::No);

    // Finish in the actual layout save, after the question has been answered.
    // The incoming file has been prepared but must not replace the new PB.
    app.config.update(|config| {
        config.set_test_writer(move |_| {
            drop(auto_splitter.split());
        })
    });
    respond(&mut app, &fonts, Label::Yes);
    assert_eq!(game(&app), "Current");
    assert!(!app.shared_layout.is_modified());
    let times = question(&app);
    assert_eq!(
        app.windows.get_mut(times).unwrap().definition(None).title,
        resolve(Label::UpdateTimesQuestionTitle, lang)
    );
    respond(&mut app, &fonts, Label::Cancel);
    assert_eq!(game(&app), "Current");
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
}

#[test]
fn invalid_documents_report_errors_before_confirmation_or_timer_mutation() {
    let directory = tempfile::tempdir().unwrap();
    let splits = directory.path().join("broken.lss");
    let layout = directory.path().join("empty.ls1l");
    let missing = directory.path().join("missing.lss");
    fs::write(&splits, "fixture.invalid-splits").unwrap();
    fs::write(&layout, r#"{"components":[]}"#).unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        for path in [&splits, &layout, &missing] {
            let mut app = application(lang);
            let timer = app.windows.main().unwrap().shared_timer();
            timer.write().unwrap().start().unwrap();
            let previous_game = game(&app);
            let config = app
                .config
                .read(|config| serde_json::to_string(config).unwrap());
            app.on_open_files(vec![path.clone()]);
            app.on_lifecycle_work();

            assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
            assert_eq!(game(&app), previous_game);

            assert_eq!(
                app.config
                    .read(|config| serde_json::to_string(config).unwrap()),
                config
            );

            let dialog = question(&app);

            assert_eq!(
                app.windows.get_mut(dialog).unwrap().definition(None).title,
                resolve(
                    document_errors::open_failed_title(Kind::for_path(path)),
                    lang
                ),
            );
        }
    }
}

#[test]
fn auxiliary_windows_delay_deliveries_and_cancel_discards_only_its_batch() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.lss");
    let discarded = directory.path().join("discarded.lss");
    let independent = directory.path().join("independent.lss");
    write_run(&first, "fixture.first");
    write_run(&discarded, "fixture.discarded");
    write_run(&independent, "fixture.independent");
    let mut app = application(Lang::German);
    dirty_splits(&app);
    let previous = game(&app);
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::Settings));
    app.on_open_files(vec![first, discarded]);
    app.on_open_files(vec![independent.clone()]);
    app.on_lifecycle_work();
    assert!(!app.windows.has_dialogs());
    assert_eq!(game(&app), previous);

    app.close_window(SETTINGS_WINDOW_KEY);
    app.on_lifecycle_work();
    respond(&mut app, &fonts, Label::Cancel);
    app.on_lifecycle_work();
    respond(&mut app, &fonts, Label::No);
    app.on_lifecycle_work();
    assert_eq!(game(&app), "fixture.independent");

    assert_eq!(
        app.config.read(Config::current_splits_path),
        Some(independent)
    );

    assert!(!app.windows.has_dialogs() && app.pending.documents.is_empty());
}

#[test]
fn file_snapshots_survive_confirmations_and_batches_advance_in_order() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let splits = directory.path().join("incoming.lss");
    let layout = directory.path().join("incoming.LS1L");
    write_run(&splits, "fixture.prepared");
    write_layout(&layout);
    let mut app = application(Lang::Japanese);
    dirty_splits(&app);
    app.shared_layout.open_editor();
    app.shared_layout.mark_editor_modified();
    app.shared_layout.close_editor_and_commit();
    app.on_open_files(vec![splits.clone(), layout.clone()]);
    app.on_lifecycle_work();
    write_run(&splits, "fixture.changed-after-confirmation");
    respond(&mut app, &fonts, Label::No);
    assert_eq!(game(&app), "fixture.prepared");

    app.on_lifecycle_work();
    let dialog = question(&app);

    assert_eq!(
        app.windows.get_mut(dialog).unwrap().definition(None).title,
        resolve(Label::SaveLayoutQuestionTitle, Lang::Japanese)
    );

    fs::remove_file(&layout).unwrap();
    respond(&mut app, &fonts, Label::No);
    app.on_lifecycle_work();
    assert_eq!(app.shared_layout.settings().components.len(), 1);
    assert_eq!(app.config.read(Config::current_layout_path), Some(layout));
    assert!(app.config.read(Config::direct_layout_save_path).is_some());
    assert!(!app.windows.has_dialogs() && app.pending.documents.is_empty());
}

#[test]
fn reopen_targets_existing_timer_or_its_deepest_dialog_without_resurrection() {
    let mut app = application(Lang::English);
    assert_eq!(app.on_reopen(), Some(MAIN_WINDOW_KEY));

    app.open_message_dialog(
        MAIN_WINDOW_KEY,
        String::new(),
        String::new(),
        MessageDialogKind::Info,
    );

    let owner = question(&app);
    app.open_message_dialog(owner, String::new(), String::new(), MessageDialogKind::Info);
    let child = app.windows.ownership().children(owner)[0];
    assert_eq!(app.on_reopen(), Some(child));
    app.close_window(owner);
    assert_eq!(app.on_reopen(), Some(MAIN_WINDOW_KEY));
    app.close_window(MAIN_WINDOW_KEY);
    assert_eq!(app.on_reopen(), None);
    assert!(app.windows().is_empty());
}

#[test]
fn a_failed_open_discards_remaining_paths_and_empty_deliveries_stay_idle() {
    let directory = tempfile::tempdir().unwrap();
    let rejected = directory.path().join("missing.lss");
    let skipped = directory.path().join("skipped.lss");
    write_run(&skipped, "fixture.must-not-open");
    let mut app = application(Lang::Dutch);
    let original = game(&app);
    app.on_open_files(Vec::new());
    app.on_lifecycle_work();
    assert!(app.pending.documents.is_empty() && !app.windows.has_dialogs());

    app.on_open_files(vec![rejected, skipped]);
    app.on_lifecycle_work();
    let error = question(&app);
    app.close_window(error);
    app.on_lifecycle_work();
    assert_eq!(game(&app), original);
    assert!(app.pending.documents.is_empty() && !app.windows.has_dialogs());
    app.take_global_redraw_request();
    assert!(!app.take_global_redraw_request());
}

#[test]
fn known_splits_open_through_the_replacement_questions() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let known = directory.path().join("known.lss");
    write_run(&known, "fixture.known");

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        app.on_open_files(vec![known.clone()]);
        app.on_lifecycle_work();
        app.handle_main_window_command(MainWindowCommand::BeginWorkflow(
            crate::workflows::save_before_action::MainWindowWorkflow::NewSplits,
        ));
        dirty_splits(&app);
        assert_ne!(game(&app), "fixture.known");

        let update = app
            .windows
            .main_mut()
            .unwrap()
            .apply_menu_command(crate::ui::menu::model::Command::OpenKnownSplits(0));
        let Some(MainWindowCommand::OpenKnown(Kind::Splits, path)) = update.message else {
            panic!("a known file opens through the application");
        };
        assert_eq!(path, known);
        app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Splits, path));

        // Unsaved splits are asked about before the known file replaces them.
        let dialog = question(&app);
        assert_eq!(
            app.windows.get_mut(dialog).unwrap().definition(None).title,
            resolve(Label::SaveSplitsQuestionTitle, lang)
        );
        respond(&mut app, &fonts, Label::No);
        assert_eq!(game(&app), "fixture.known");
        assert_eq!(
            app.config.read(Config::current_splits_path),
            Some(known.clone())
        );
        assert!(!app.windows.has_dialogs());
    }
}

#[test]
fn saving_before_open_records_only_the_attempt_times_the_runner_accepts() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let current = directory.path().join("current.lss");
    let incoming = directory.path().join("incoming.lss");
    write_run(&incoming, "Incoming");

    for (answer, include) in [(Label::No, false), (Label::Yes, true)] {
        write_run(&current, "Current");
        let mut app = application(Lang::English);
        app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Splits, current.clone()));
        dirty_splits(&app);
        let timer = app.windows.main().unwrap().shared_timer();
        {
            let mut timer = timer.write().unwrap();
            timer.start().unwrap();
            timer.split().unwrap();
            assert!(timer.current_attempt_has_new_best_times());
        }

        app.handle_main_window_command(MainWindowCommand::OpenKnown(
            Kind::Splits,
            incoming.clone(),
        ));
        respond(&mut app, &fonts, answer);
        respond(&mut app, &fonts, Label::Yes);
        assert_eq!(game(&app), "Incoming");

        let (run, _, _, _) = document::RunFile::read(current.clone())
            .unwrap()
            .into_parts();
        assert_eq!(run.game_name(), "fixture.unsaved-game");
        assert_eq!(
            run.segment(0)
                .personal_best_split_time()
                .real_time
                .is_some(),
            include
        );
        assert_eq!(run.attempt_history().len(), usize::from(include));
    }
}

#[test]
fn saving_before_reopening_the_current_file_opens_what_was_saved() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let current = directory.path().join("current.lss");
    write_run(&current, "fixture.on-disk");

    for &lang in SUPPORTED_LANGUAGES {
        write_run(&current, "fixture.on-disk");
        let mut app = application(lang);
        app.on_open_files(vec![current.clone()]);
        app.on_lifecycle_work();
        assert_eq!(game(&app), "fixture.on-disk");

        // The open file is edited, then picked from the known files again,
        // and the edits are saved when asked.
        dirty_splits(&app);
        app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Splits, current.clone()));
        respond(&mut app, &fonts, Label::Yes);

        assert_eq!(game(&app), "fixture.unsaved-game");
        assert!(
            fs::read_to_string(&current)
                .unwrap()
                .contains("fixture.unsaved-game")
        );
        assert!(!app.windows.has_dialogs());
    }
}

#[test]
fn saving_before_reopening_the_current_layout_opens_the_saved_edit() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let current = directory.path().join("current.ls1l");
    write_layout(&current);
    let mut app = application(Lang::English);
    app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Layout, current.clone()));
    app.shared_layout.open_editor();
    app.shared_layout.try_with_editor_mut(|editor| {
        editor.add_component(livesplit_core::component::Timer::default())
    });
    app.shared_layout.mark_editor_modified();
    app.shared_layout.close_editor_and_commit();
    assert_eq!(app.shared_layout.settings().components.len(), 2);
    app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Layout, current));
    respond(&mut app, &fonts, Label::Yes);
    assert_eq!(app.shared_layout.settings().components.len(), 2);
    assert!(!app.windows.has_dialogs());
}

#[test]
fn a_known_file_that_cannot_be_read_reports_it_without_asking_first() {
    let directory = tempfile::tempdir().unwrap();
    let known = directory.path().join("moved-away.lss");
    write_run(&known, "fixture.known");
    let mut app = application(Lang::French);
    app.on_open_files(vec![known.clone()]);
    app.on_lifecycle_work();
    dirty_splits(&app);
    fs::remove_file(&known).unwrap();

    let timer = app.windows.main().unwrap().shared_timer();
    timer.write().unwrap().start().unwrap();
    app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Splits, known.clone()));

    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    let dialog = question(&app);
    assert_eq!(
        app.windows.get_mut(dialog).unwrap().definition(None).title,
        resolve(Label::OpenSplitsFailedTitle, Lang::French)
    );
}

#[test]
fn a_forgotten_known_index_opens_nothing() {
    let mut app = application(Lang::English);
    let update = app
        .windows
        .main_mut()
        .unwrap()
        .apply_menu_command(crate::ui::menu::model::Command::OpenKnownSplits(0));
    assert!(update.message.is_none());
}

#[track_caller]
pub fn modify_layout(app: &LiveSplitOne) {
    app.shared_layout.open_editor();
    app.shared_layout
        .try_with_editor_mut(LayoutEditor::duplicate_component)
        .unwrap();
    app.shared_layout.mark_editor_modified();
    app.shared_layout.close_editor_and_commit();
}

#[test]
fn known_layouts_open_through_the_replacement_questions() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    // The history says it is a layout, whatever its extension says.
    let known = directory.path().join("known.lss");
    write_layout(&known);

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Layout, known.clone()));
        assert_eq!(
            app.config.read(Config::current_layout_path),
            Some(known.clone())
        );
        app.handle_main_window_command(MainWindowCommand::BeginWorkflow(
            crate::workflows::save_before_action::MainWindowWorkflow::NewLayout,
        ));
        assert_eq!(app.config.read(Config::current_layout_path), None);
        modify_layout(&app);

        let update = app
            .windows
            .main_mut()
            .unwrap()
            .apply_menu_command(crate::ui::menu::model::Command::OpenKnownLayout(0));
        let Some(MainWindowCommand::OpenKnown(Kind::Layout, path)) = update.message else {
            panic!("a known layout opens through the application");
        };
        assert_eq!(path, known);
        app.handle_main_window_command(MainWindowCommand::OpenKnown(Kind::Layout, path));

        // An unsaved layout is asked about before the known file replaces it.
        let dialog = question(&app);
        assert_eq!(
            app.windows.get_mut(dialog).unwrap().definition(None).title,
            resolve(Label::SaveLayoutQuestionTitle, lang)
        );
        respond(&mut app, &fonts, Label::No);
        assert_eq!(app.shared_layout.settings().components.len(), 1);
        assert_eq!(
            app.config.read(Config::current_layout_path),
            Some(known.clone())
        );
        assert!(!app.windows.has_dialogs());
    }
}

#[test]
fn a_known_layout_that_cannot_be_read_reports_it_without_asking_first() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = application(Lang::French);
    modify_layout(&app);
    app.handle_main_window_command(MainWindowCommand::OpenKnown(
        Kind::Layout,
        directory.path().join("moved-away.ls1l"),
    ));

    let dialog = question(&app);
    assert_eq!(
        app.windows.get_mut(dialog).unwrap().definition(None).title,
        resolve(Label::OpenLayoutFailedTitle, Lang::French)
    );
}

#[test]
fn a_linked_layout_uses_the_snapshot_or_the_runners_own_save() {
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let layout = dir.path().join("current.ls1l");
    let splits = dir.path().join("linked.lss");
    write_linked_run(
        &splits,
        "Incoming",
        Some(LinkedLayout::Path(layout.to_str().unwrap().into())),
    );

    for (answer, components) in [(Label::Yes, 2), (Label::No, 1)] {
        write_layout(&layout);
        let mut app = application(Lang::Japanese);
        app.open_document(Kind::Layout, layout.clone());
        modify_layout(&app);
        app.on_open_files(vec![splits.clone()]);
        app.on_lifecycle_work();
        let key = question(&app);
        assert_eq!(
            app.windows.get_mut(key).unwrap().definition(None).title,
            resolve(Label::SaveLayoutQuestionTitle, Lang::Japanese)
        );
        // Another writer cannot change what No installs. Yes must install
        // the exact edited layout saved over that same file.
        fs::write(&layout, b"external change").unwrap();
        respond(&mut app, &fonts, answer);
        assert_eq!(game(&app), "Incoming");
        assert_eq!(app.shared_layout.settings().components.len(), components);
        assert_eq!(
            app.config.read(Config::current_layout_path),
            Some(layout.clone())
        );
        assert!(!app.shared_layout.is_modified());
    }
}

#[test]
fn unusable_or_absent_links_leave_the_dirty_layout_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let splits = dir.path().join("incoming.lss");
    let missing = dir.path().join("missing.ls1l");
    let invalid = dir.path().join("invalid.ls1l");
    fs::write(&invalid, b"invalid").unwrap();
    for link in [None, Some(missing), Some(invalid)] {
        let mut app = application(Lang::English);
        modify_layout(&app);
        let count = app.shared_layout.settings().components.len();
        write_linked_run(
            &splits,
            "Incoming",
            link.map(|path| LinkedLayout::Path(path.to_str().unwrap().into())),
        );
        app.open_document(Kind::Splits, splits.clone());
        assert!(!app.windows.has_dialogs());
        assert_eq!(game(&app), "Incoming");
        assert_eq!(app.shared_layout.settings().components.len(), count);
        assert!(app.shared_layout.is_modified());
    }
}

#[test]
fn saving_a_layout_over_the_pending_splits_stops_before_reset() {
    let lang = Lang::French;
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.lss");
    let next = dir.path().join("next.lss");
    write_layout(&path);
    write_run(&next, "Next");
    let mut app = application(lang);
    app.open_document(Kind::Layout, path.clone());
    modify_layout(&app);
    let previous = game(&app);
    let timer = app.windows.main().unwrap().shared_timer();
    timer.write().unwrap().start().unwrap();

    // Another program reused the open layout's filename for splits. Saving
    // our edits during the open question makes it a layout again.
    write_linked_run(&path, "Incoming", Some(LinkedLayout::Default));
    app.on_open_files(vec![path.clone(), next]);
    app.on_lifecycle_work();
    respond(&mut app, &fonts, Label::No);
    respond(&mut app, &fonts, Label::Yes);

    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    assert_eq!(game(&app), previous);
    assert!(app.pending.documents.is_empty());
    let key = question(&app);
    assert_eq!(
        app.windows.get_mut(key).unwrap().definition(None).title,
        resolve(Label::OpenSplitsFailedTitle, lang)
    );
    let (saved, _) = document::read_layout(&path).unwrap();
    assert_eq!(saved.components.len(), 2);
}

#[test]
fn saving_splits_over_an_incoming_layout_link_preserves_layout_edits() {
    let lang = Lang::English;
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("outgoing.lss");
    let incoming = dir.path().join("incoming.lss");
    write_run(&path, "Outgoing");
    let mut app = application(lang);
    app.open_document(Kind::Splits, path.clone());
    dirty_splits(&app);
    modify_layout(&app);
    let edited = app.shared_layout.settings().components.len();

    write_layout(&path);
    write_linked_run(
        &incoming,
        "Incoming",
        Some(LinkedLayout::Path(path.to_str().unwrap().into())),
    );
    app.open_document(Kind::Splits, incoming);
    respond(&mut app, &fonts, Label::Yes);

    // The splits save succeeded, so its destination can no longer supply a
    // linked layout. Opening the run must leave our edited layout in place.
    assert_eq!(game(&app), "Incoming");
    assert!(!app.windows.has_dialogs());
    assert_eq!(app.shared_layout.settings().components.len(), edited);
    assert!(app.shared_layout.is_modified());
    assert!(app.config.read(Config::current_layout_path).is_none());
    assert_eq!(
        document::read_run(&path).unwrap().0.game_name(),
        "fixture.unsaved-game"
    );
}

#[test]
fn a_failed_layout_save_aborts_a_linked_open_before_reset() {
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let current = dir.path().join("current.ls1l");
    let incoming = dir.path().join("incoming.lss");
    write_layout(&current);
    write_linked_run(&incoming, "Incoming", Some(LinkedLayout::Default));
    let mut app = application(Lang::English);
    app.open_document(Kind::Layout, current.clone());
    modify_layout(&app);
    let previous = game(&app);
    let timer = app.windows.main().unwrap().shared_timer();
    timer.write().unwrap().start().unwrap();
    app.open_document(Kind::Splits, incoming);
    respond(&mut app, &fonts, Label::No); // Skip saving the running splits.

    // A directory at the save destination fails equally on all supported systems.
    fs::remove_file(&current).unwrap();
    fs::create_dir(&current).unwrap();
    respond(&mut app, &fonts, Label::Yes);
    let key = question(&app);
    assert_eq!(
        app.windows.get_mut(key).unwrap().definition(None).title,
        resolve(Label::SaveLayoutFailedTitle, Lang::English)
    );
    assert_eq!(game(&app), previous);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    assert!(app.shared_layout.is_modified());
    assert_eq!(app.config.read(Config::current_layout_path), Some(current));
}

#[test]
fn a_failed_splits_save_preserves_the_file_and_live_edits_for_retry() {
    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let current = dir.path().join("current.lss");
    let incoming = dir.path().join("incoming.lss");
    write_run(&current, "Original");
    write_run(&incoming, "Incoming");
    let original = fs::read(&current).unwrap();
    let mut app = application(Lang::English);
    app.open_document(Kind::Splits, current.clone());
    dirty_splits(&app);

    let writable = fs::metadata(&current).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&current, read_only).unwrap();
    app.open_document(Kind::Splits, incoming.clone());
    respond(&mut app, &fonts, Label::Yes);
    let dialog = question(&app);
    assert_eq!(
        app.windows.get_mut(dialog).unwrap().definition(None).title,
        resolve(Label::SaveSplitsFailedTitle, Lang::English)
    );
    assert_eq!(fs::read(&current).unwrap(), original);
    assert_eq!(game(&app), "fixture.unsaved-game");
    assert!(
        app.windows
            .main()
            .unwrap()
            .current_run()
            .has_been_modified()
    );

    fs::set_permissions(&current, writable).unwrap();
    app.close_window(dialog);
    app.open_document(Kind::Splits, incoming);
    respond(&mut app, &fonts, Label::Yes);
    assert_eq!(game(&app), "Incoming");
    let (run, _, _, _) = document::RunFile::read(current).unwrap().into_parts();
    assert_eq!(run.game_name(), "fixture.unsaved-game");
}
