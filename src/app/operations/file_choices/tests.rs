//! File chooser continuations through the real windowless application.
//!
//! No chooser is shown: the fixture has no native windows, so starting one
//! fails as it does when its window is gone, and answers are delivered to the
//! continuation directly. A chooser that never answers stands in for an open
//! one. Saving uses a session configuration that is never persisted.

use crate::{
    app::{
        LiveSplitOne,
        operations::{
            documents::tests::{application, write_layout, write_run},
            file_choices::{FileChoiceInProgress, FileFollowUp, FilePurpose},
        },
        tests::support::{dirty_splits, question, respond},
    },
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    storage::{
        documents::{self as document, AttemptTimes, Kind, SplitsSnapshot, default_run},
        replacement::Overwrite,
    },
    timer::commands::ResetRequestCompletion,
    ui::{
        commands::{MainWindowWorkflowResponse, WorkflowCompletion},
        windows::{
            FileStep, ImageRow, LAYOUT_EDITOR_WINDOW_KEY, LayoutEditorWindow, MAIN_WINDOW_KEY,
            MainWindowFile, WindowContent,
        },
    },
    workflows::save_before_action::{
        MainWindowWorkflow, SaveTarget, SplitsSave, WorkflowAnswer, WorkflowSave, WorkflowStep,
    },
};
use livesplit_core::{
    Lang, Layout, Run, Segment, Timer, TimerPhase, event,
    settings::{BackgroundImage, LayoutBackground},
};
use livesplit_gui::{
    Application, BackgroundExecutor, FontContext, FullscreenMode, IdleRuntime, QuitDecision,
    QuitReason, QuitResponse, WindowKey, WindowLevel, WindowPresentation,
    accesskit::Role,
    defer_quit,
    file_chooser::{ChooserFailure, FailureReason, FileChoice, FileChooser, PendingFile},
    graphics::text::FontMgr,
};
use std::{
    assert_matches, fs,
    pin::Pin,
    task::{Context, Poll, Waker},
};

/// The save step of quitting with modified splits, as the workflow reaches it.
#[track_caller]
fn quit_save(app: &LiveSplitOne) -> WorkflowSave {
    let window = app.windows.main().unwrap();
    let state = window.main_window_dialog_state();
    let WorkflowStep::CheckSplits(workflow) = MainWindowWorkflow::Exit.begin(state) else {
        panic!("quitting without new best times checks the splits first");
    };
    let WorkflowStep::Question(question) = window.check_workflow_splits(workflow) else {
        panic!("modified splits ask whether to save them");
    };
    let WorkflowStep::Save(save) = question.answer(WorkflowAnswer::Yes) else {
        panic!("answering yes saves the splits");
    };
    save
}

fn file_to_save(save: &WorkflowSave) -> MainWindowFile {
    match save.target() {
        SaveTarget::Splits(policy) => MainWindowFile::SaveSplits(policy),
        SaveTarget::Layout => MainWindowFile::SaveLayout,
    }
}

/// Leave a chooser open for `owner` that never answers.
#[track_caller]
fn open_chooser(app: &mut LiveSplitOne, owner: WindowKey) -> IdleRuntime {
    let (executor, runtime): (BackgroundExecutor, IdleRuntime) =
        BackgroundExecutor::idle_for_tests().unwrap();
    app.pending.file_choice = Some(FileChoiceInProgress {
        pending: PendingFile::unanswered_for_tests(&executor),
        owner,
        purpose: FilePurpose::Main(MainWindowFile::Open(Kind::Splits), FileFollowUp::Nothing),
    });
    app.sync_main_window_dialog_state();
    runtime
}

#[test]
fn a_save_that_cannot_show_its_chooser_reports_it_and_cancels_the_quit() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        dirty_splits(&app);
        let QuitResponse::Deferred(pending) = app.on_quit_requested(QuitReason::Application) else {
            panic!("unsaved splits defer quitting");
        };

        // The splits have no file yet, so saving them needs a chooser, which
        // the windowless fixture cannot show.
        respond(&mut app, &fonts, Label::Yes);
        let dialog = question(&app);
        let dialog = app.windows.get_mut(dialog).unwrap();
        assert_eq!(
            dialog.definition(None).title,
            resolve(Label::FileChooserFailedTitle, lang)
        );
        // The reason in the user's language; the technical detail only goes
        // to diagnostics.
        let (tree, _) = dialog
            .accessibility_tree("fixture", &fonts, 500.0, 360.0)
            .unwrap()
            .into_parts();
        let reason = resolve(Label::FileChooserUnavailable, lang);
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Label && node.value() == Some(reason))
        );
        assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
        assert!(app.pending.file_choice.is_none());
        assert!(app.windows.contains(MAIN_WINDOW_KEY));
    }
}

#[test]
fn every_chooser_failure_shows_only_its_localized_reason() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        for (reason, label) in [
            (FailureReason::Unavailable, Label::FileChooserUnavailable),
            (FailureReason::Interrupted, Label::FileChooserInterrupted),
            (FailureReason::NotLocal, Label::FileChooserNotLocal),
        ] {
            let mut app = application(lang);
            app.finish_file_choice(
                MAIN_WINDOW_KEY,
                FilePurpose::Main(MainWindowFile::Open(Kind::Splits), FileFollowUp::Nothing),
                FileChoice::Failed(ChooserFailure::new(reason, "fixture.technical-detail")),
            );
            let key = question(&app);
            let (tree, _) = app
                .windows
                .get_mut(key)
                .unwrap()
                .accessibility_tree("fixture", &fonts, 500.0, 360.0)
                .unwrap()
                .into_parts();
            assert!(tree.nodes.iter().any(|(_, node)| node.role() == Role::Label
                && node.value() == Some(resolve(label, lang))));
            assert!(!tree.nodes.iter().any(|(_, node)| {
                node.value()
                    .or_else(|| node.label())
                    .is_some_and(|text| text.contains("fixture.technical-detail"))
            }));
        }
    }
}

#[test]
fn a_chosen_save_path_resumes_the_waiting_workflow() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("chosen.lss");
    let mut app = application(Lang::English);
    dirty_splits(&app);
    let save = quit_save(&app);
    let (pending, completion) = defer_quit();

    app.finish_file_choice(
        MAIN_WINDOW_KEY,
        FilePurpose::Main(
            file_to_save(&save),
            FileFollowUp::Workflow {
                save,
                completion: WorkflowCompletion::Quit(completion),
            },
        ),
        FileChoice::Selected(path.clone()),
    );

    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("fixture.unsaved-game")
    );
    assert_eq!(pending.decision(), Some(QuitDecision::Allowed));
    assert!(!app.windows.contains(MAIN_WINDOW_KEY));
}

#[test]
fn layout_save_as_during_quit_offers_to_save_the_new_run_link() {
    use crate::{
        app::operations::documents::tests::{modify_layout, write_linked_run},
        storage::documents::RunFile,
    };
    use livesplit_core::run::LinkedLayout;

    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let splits = dir.path().join("current.lss");
    let layout = dir.path().join("chosen.ls1l");
    let lang = Lang::English;

    for answer in [Label::Yes, Label::No, Label::Cancel] {
        write_linked_run(&splits, "Current", Some(LinkedLayout::Default));
        let mut app = application(lang);
        app.open_document(Kind::Splits, splits.clone());
        modify_layout(&app);
        let window = app.windows.main_mut().unwrap();
        let timer = window.shared_timer();
        timer.write().unwrap().start().unwrap();
        timer.write().unwrap().split().unwrap();

        // The runner declined the new PB, saved the splits, then agreed to
        // save the modified layout. Resume the real chooser with its new name.
        assert!(
            window
                .save_splits(SplitsSave::Confirmed(
                    AttemptTimes::Discard,
                    window.main_window_dialog_state().attempt
                ))
                .saved()
                .is_some()
        );
        let state = window.main_window_dialog_state();
        let WorkflowStep::Question(update_times) = MainWindowWorkflow::Exit.begin(state) else {
            panic!("the new PB requires a timing decision");
        };
        let WorkflowStep::CheckSplits(confirmed) = update_times.answer(WorkflowAnswer::No) else {
            panic!("declining the new PB should continue to file decisions");
        };
        let WorkflowStep::Question(question_to_save) =
            window.check_workflow_layout(confirmed, false)
        else {
            panic!("the modified layout requires confirmation");
        };
        let WorkflowStep::Save(save) = question_to_save.answer(WorkflowAnswer::Yes) else {
            panic!("Yes must save the layout");
        };
        let (pending, completion) = defer_quit();
        app.finish_file_choice(
            MAIN_WINDOW_KEY,
            FilePurpose::Main(
                MainWindowFile::SaveLayout,
                FileFollowUp::Workflow {
                    save,
                    completion: WorkflowCompletion::Quit(completion),
                },
            ),
            FileChoice::Selected(layout.clone()),
        );

        assert_eq!(pending.decision(), None);
        let key = question(&app);
        assert_eq!(
            app.windows.get_mut(key).unwrap().definition(None).title,
            resolve(Label::SaveSplitsQuestionTitle, lang)
        );
        respond(&mut app, &fonts, answer);
        let disk = RunFile::read(splits.clone()).unwrap().into_parts().0;
        let new_link = LinkedLayout::Path(layout.to_str().unwrap().into());
        let expected_link = if matches!(answer, Label::Yes) {
            &new_link
        } else {
            &LinkedLayout::Default
        };
        assert_eq!(disk.linked_layout(), Some(expected_link));
        assert!(
            disk.segment(0)
                .personal_best_split_time()
                .real_time
                .is_none()
        );
        if matches!(answer, Label::Cancel) {
            assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
            assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
            assert_eq!(timer.read().unwrap().run().linked_layout(), Some(&new_link));
            assert!(timer.read().unwrap().run().has_been_modified());
        } else {
            assert_eq!(pending.decision(), Some(QuitDecision::Allowed));
        }
    }
}

#[test]
fn choosing_an_unchanged_layout_link_does_not_reopen_a_splits_decision() {
    use livesplit_core::run::LinkedLayout;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.ls1l");
    let lang = Lang::English;
    for link in [
        None,
        Some(LinkedLayout::Path(path.to_str().unwrap().into())),
    ] {
        let mut app = application(lang);
        let window = app.windows.main_mut().unwrap();
        let mut run = default_run(lang);
        run.set_linked_layout(link.clone());
        run.mark_as_modified();
        let timer = window.shared_timer();
        timer.write().unwrap().set_run(run).unwrap();
        let step = FileStep::Finished(window.save_layout_to(path.clone()));
        assert!(step.saved().is_some());
        assert!(!step.relinked_run());
        assert_eq!(timer.read().unwrap().run().linked_layout(), link.as_ref());
    }
}

#[test]
fn a_finish_during_save_before_quit_gets_its_own_update_times_question() {
    let dir = tempfile::tempdir().unwrap();
    let lang = Lang::English;
    let mut app = application(lang);
    let timer = app.windows.main().unwrap().shared_timer();
    timer.write().unwrap().start().unwrap();
    let save = quit_save(&app);
    let (pending, completion) = defer_quit();
    let completion = WorkflowCompletion::Quit(completion);

    // Complete the attempt during the preferences part of the real save. The
    // user had agreed to write an unfinished attempt, before the PB existed.
    let saved = SplitsSnapshot::capture(&timer, |_| Some(AttemptTimes::Include))
        .unwrap()
        .save(dir.path().join("attempt.lss"), |path, source| {
            timer.try_write().unwrap().split().unwrap();
            app.config
                .update(|config| config.record_splits_save(path, source));
        })
        .unwrap();
    let step = app
        .finish_workflow_save(save, &completion, FileStep::Finished(Ok(saved.into())))
        .unwrap();
    app.continue_main_window_workflow(MainWindowWorkflowResponse { step, completion });

    let dialog = question(&app);
    assert_eq!(
        app.windows.get_mut(dialog).unwrap().definition(None).title,
        resolve(Label::UpdateTimesQuestionTitle, lang)
    );
    assert_eq!(pending.decision(), None);
    let fonts = FontContext::new(FontMgr::new());
    respond(&mut app, &fonts, Label::Cancel);
    assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
    assert!(timer.read().unwrap().run().has_been_modified());
}

#[test]
fn a_finish_before_selecting_a_splits_destination_leaves_the_file_alone() {
    use livesplit_core::event::CommandSink;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("existing.lss");
    let original = b"previous contents";
    fs::write(&path, original).unwrap();
    let lang = Lang::Dutch;
    let mut app = application(lang);
    let window = app.windows.main().unwrap();
    let auto_splitter = window.auto_splitter_command_sink();
    let timer = window.shared_timer();
    drop(auto_splitter.start());
    let save = quit_save(&app);
    let (pending, completion) = defer_quit();

    // The runner agreed to save an unfinished attempt. The new PB must be
    // confirmed even if a native chooser already approved overwriting a file.
    drop(auto_splitter.split());
    app.finish_file_choice(
        MAIN_WINDOW_KEY,
        FilePurpose::Main(
            file_to_save(&save),
            FileFollowUp::Workflow {
                save,
                completion: WorkflowCompletion::Quit(completion),
            },
        ),
        FileChoice::Selected(path.clone()),
    );
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(pending.decision(), None);
    let times = question(&app);
    assert_eq!(
        app.windows.get_mut(times).unwrap().definition(None).title,
        resolve(Label::UpdateTimesQuestionTitle, lang)
    );
    respond(&mut app, &FontContext::new(FontMgr::new()), Label::Cancel);
    assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
}

#[test]
fn chooser_resumed_saves_refresh_prepared_splits_and_layouts() {
    use crate::{
        app::operations::documents::tests::game,
        storage::documents::{Kind, OpenRequest, Prepared},
        workflows::save_before_action::MainWindowDialogState,
    };
    for kind in [Kind::Splits, Kind::Layout] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(if kind == Kind::Splits {
            "saved.lss"
        } else {
            "saved.ls1l"
        });
        match kind {
            Kind::Splits => write_run(&path, "fixture.old"),
            Kind::Layout => write_layout(&path),
        }
        let request = OpenRequest::new(
            Prepared::read_as(kind, path.clone()).unwrap(),
            Vec::new().into_iter(),
        );
        let mut app = application(Lang::English);
        let state = MainWindowDialogState {
            splits_modified: kind == Kind::Splits,
            modified_layout: (kind == Kind::Layout).then(Default::default),
            ..Default::default()
        };
        let workflow = if kind == Kind::Splits {
            MainWindowWorkflow::OpenSplits
        } else {
            MainWindowWorkflow::OpenLayout
        };
        let WorkflowStep::CheckSplits(confirmed) = workflow.begin(state) else {
            panic!("opening inspects modified documents");
        };
        let step = if kind == Kind::Splits {
            dirty_splits(&app);
            app.windows.main().unwrap().check_workflow_splits(confirmed)
        } else {
            // The current unsaved layout has more components than the prepared
            // destination, making a missed chooser refresh observable.
            confirmed.check_layout(state, false, None)
        };
        let expected_components = app.shared_layout.settings().components.len();
        let WorkflowStep::Question(question) = step else {
            panic!("modified data asks to save");
        };
        let WorkflowStep::Save(save) = question.answer(WorkflowAnswer::Yes) else {
            panic!("yes requests a save");
        };
        app.finish_file_choice(
            MAIN_WINDOW_KEY,
            FilePurpose::Main(
                file_to_save(&save),
                FileFollowUp::Workflow {
                    save,
                    completion: WorkflowCompletion::OpenDocument(request.clone()),
                },
            ),
            FileChoice::Selected(path),
        );
        assert!(request.take().is_none());
        assert!(!app.windows.has_dialogs());
        match kind {
            Kind::Splits => assert_eq!(game(&app), "fixture.unsaved-game"),
            Kind::Layout => assert_eq!(
                app.shared_layout.settings().components.len(),
                expected_components
            ),
        }
    }
}

#[test]
fn an_invalid_saved_snapshot_drops_the_open_batch_and_reports_failure() {
    use crate::storage::documents::{Kind, OpenRequest, Prepared, Saved};
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("saved.lss");
    write_run(&path, "fixture.old");
    let request = OpenRequest::new(
        Prepared::read(path.clone()).unwrap(),
        vec![directory.path().join("next.lss")].into_iter(),
    );
    let saved = Saved::write(
        Kind::Splits,
        &path,
        b"invalid serialized content".to_vec(),
        Overwrite::Allow,
    )
    .unwrap();
    let mut app = application(Lang::English);
    app.refresh_saved_document(
        &WorkflowCompletion::OpenDocument(request.clone()),
        &FileStep::Finished(Ok(saved.into())),
    );
    assert!(request.take().is_none());
    assert_eq!(app.windows.dialog_count(), 1);
    assert!(app.pending.documents.is_empty());
}

#[test]
fn a_cancelled_or_failed_save_chooser_stops_the_waiting_workflow() {
    for (choice, reported) in [
        (FileChoice::Cancelled, false),
        (
            FileChoice::Failed(ChooserFailure::new(
                FailureReason::Interrupted,
                "fixture.portal: 診断",
            )),
            true,
        ),
    ] {
        let mut app = application(Lang::English);
        dirty_splits(&app);
        let save = quit_save(&app);
        let (pending, completion) = defer_quit();

        app.finish_file_choice(
            MAIN_WINDOW_KEY,
            FilePurpose::Main(
                file_to_save(&save),
                FileFollowUp::Workflow {
                    save,
                    completion: WorkflowCompletion::Quit(completion),
                },
            ),
            choice,
        );

        assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
        assert!(app.windows.contains(MAIN_WINDOW_KEY));
        assert_eq!(app.windows.dialog_count(), usize::from(reported));
        assert!(
            app.windows
                .main()
                .unwrap()
                .main_window_dialog_state()
                .splits_modified
        );
    }
}

#[test]
fn a_stale_reset_chooser_cannot_write_or_consume_a_new_documents_reset() {
    use livesplit_core::event::CommandSink;

    let lang = Lang::German;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.lss");
    let mut app = application(lang);
    let main = app.windows.main_mut().unwrap();
    main.reset_saves().set_enabled(true);
    let sink = main.auto_splitter_command_sink();
    drop(sink.start());
    drop(sink.reset(Some(true)));
    let original = main.reset_saves().document().unwrap();

    main.new_splits();
    drop(sink.start());
    drop(sink.reset(Some(true)));
    app.finish_file_choice(
        MAIN_WINDOW_KEY,
        FilePurpose::ResetSave(original),
        FileChoice::Selected(path.clone()),
    );

    assert!(!path.exists());
    let main = app.windows.main().unwrap();
    let current = main.reset_saves().document().unwrap();
    assert!(current != original);
    assert!(main.reset_saves().take(current).is_some());
}

#[test]
fn an_open_chooser_suspends_hotkeys_and_refuses_resets_and_other_choosers() {
    let mut app = application(Lang::English);
    let _runtime = open_chooser(&mut app, MAIN_WINDOW_KEY);

    assert!(app.has_auxiliary_windows());
    assert!(app.hotkey_blocker.is_blocked());

    // A wake without its answer keeps the chooser open.
    app.take_file_choice_answer();
    assert!(app.pending.file_choice.is_some());
    assert!(app.hotkey_blocker.is_blocked());

    let (completion, mut result) = ResetRequestCompletion::pair();
    app.begin_main_window_reset(Default::default(), completion);
    assert_matches!(
        Pin::new(&mut result).poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Err(event::Error::Busy))
    );

    // Another request is ignored rather than replacing the open chooser.
    app.begin_file_choice(
        MAIN_WINDOW_KEY,
        FileChooser::open("fixture.second"),
        FilePurpose::Main(MainWindowFile::Open(Kind::Layout), FileFollowUp::Nothing),
    );
    assert!(matches!(
        app.pending
            .file_choice
            .as_ref()
            .map(|choice| &choice.purpose),
        Some(FilePurpose::Main(MainWindowFile::Open(Kind::Splits), _))
    ));
    assert!(!app.windows.has_dialogs());

    app.abandon_file_choice_of(LAYOUT_EDITOR_WINDOW_KEY);
    assert!(app.pending.file_choice.is_some());
    app.abandon_file_choice_of(MAIN_WINDOW_KEY);
    app.sync_main_window_dialog_state();
    assert!(app.pending.file_choice.is_none());
    assert!(!app.hotkey_blocker.is_blocked());
}

#[test]
fn closing_the_owner_closes_its_chooser() {
    let mut app = application(Lang::English);
    let _runtime = open_chooser(&mut app, MAIN_WINDOW_KEY);

    app.close_window(MAIN_WINDOW_KEY);
    assert!(app.pending.file_choice.is_none());
}

/// Open the layout editor and ask for an image for its background row.
#[track_caller]
fn request_background_image(app: &mut LiveSplitOne, fonts: &FontContext) -> ImageRow {
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    let timer = Timer::new(run)
        .expect("the timer fixture contains one valid segment")
        .into_shared();
    // Browse is available on the image page. A non-default adjustment also
    // detects rebuilding from defaults when the original row is replaced.
    let mut settings = app.shared_layout.settings();
    settings.general.background = LayoutBackground::Image(BackgroundImage {
        brightness: 0.57,
        ..Default::default()
    });
    app.shared_layout.replace(
        Layout::from_settings(settings),
        app.shared_layout.window_size(),
    );
    let editor = app.windows.set_layout_editor(LayoutEditorWindow::new(
        app.shared_layout.clone(),
        timer,
        Some(fonts.clone()),
        app.ui_state.language.reader(),
        app.ui_state.appearance.reader(),
        &app.controls,
    ));
    editor
        .request_shown_image()
        .expect("the layout settings' background image row asks for a chooser")
}

#[test]
fn browsing_returns_to_the_current_image_swatch_on_open_and_cancel() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let image = directory.path().join("background.png");
    fs::write(&image, b"fixture.image").unwrap();

    for choose in [true, false] {
        let mut app = application(Lang::English);
        let row = request_background_image(&mut app, &fonts);
        let editor = app.windows.layout_editor_mut().unwrap();
        let old = editor.shown_image().unwrap();
        editor.theme_changed();
        let current = editor.shown_image().unwrap();
        assert!(old != current);

        app.finish_file_choice(
            LAYOUT_EDITOR_WINDOW_KEY,
            FilePurpose::Image(row),
            if choose {
                FileChoice::Selected(image.clone())
            } else {
                FileChoice::Cancelled
            },
        );

        let editor = app.windows.layout_editor_mut().unwrap();
        editor
            .accessibility_tree("fixture", &fonts, 500.0, 700.0)
            .unwrap();
        assert!(editor.frame_request().deadline.is_some());
        let LayoutBackground::Image(background) = app.shared_layout.settings().general.background
        else {
            panic!("returning from the chooser must keep the image page selected");
        };
        assert_eq!(background.brightness, 0.57);
        assert_eq!(current.selected_image().is_some(), choose);
        assert!(old.selected_image().is_none());
        assert!(!app.windows.has_dialogs());
    }
}

#[test]
fn dropping_a_background_switches_from_color_and_keeps_its_adjustments() {
    use crate::ui::settings_table::fills::gradient::Fill;

    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Lang::English);
    let row = request_background_image(&mut app, &fonts);
    let owner = LAYOUT_EDITOR_WINDOW_KEY;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("background.PNG");
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png"));
    fs::write(&path, bytes).unwrap();
    app.image_control(owner, row)
        .unwrap()
        .colors
        .select(Fill::Transparent);
    app.apply_settings_controls(owner);
    assert!(matches!(
        app.shared_layout.settings().general.background,
        LayoutBackground::Gradient(_)
    ));

    app.select_background_image(owner, row, Some(path.clone()));
    let LayoutBackground::Image(background) = app.shared_layout.settings().general.background
    else {
        panic!("the drop must activate the image background");
    };
    assert_eq!(background.brightness, 0.57);
    assert!(!background.image.is_empty());
    assert!(app.pending.file_choice.is_none());
    assert!(!app.windows.has_dialogs());

    fs::write(&path, b"invalid image").unwrap();
    app.select_background_image(owner, row, Some(path));
    assert_eq!(
        app.shared_layout.settings().general.background,
        LayoutBackground::Image(background)
    );
    assert_eq!(app.windows.dialog_count(), 1);
}

#[test]
fn chosen_images_are_selected_and_unreadable_ones_reported() {
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let image = directory.path().join("background.png");
    fs::write(&image, b"fixture.image").unwrap();

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(lang);
        let row = request_background_image(&mut app, &fonts);
        app.finish_file_choice(
            LAYOUT_EDITOR_WINDOW_KEY,
            FilePurpose::Image(row),
            FileChoice::Selected(image.clone()),
        );
        let shown = app.windows.layout_editor().unwrap().shown_image().unwrap();
        assert!(shown.selected_image().is_some());
        assert!(!app.windows.has_dialogs());

        app.finish_file_choice(
            LAYOUT_EDITOR_WINDOW_KEY,
            FilePurpose::Image(row),
            FileChoice::Selected(directory.path().join("missing.png")),
        );
        let dialog = question(&app);
        assert_eq!(
            app.windows.get_mut(dialog).unwrap().definition(None).title,
            resolve(Label::FailedToOpenImageTitle, lang)
        );
    }
}

#[test]
fn saving_an_import_suggests_a_native_copy_and_preserves_the_source() {
    let lang = Lang::English;
    for (kind, source_name, suggested, original) in [
        (
            Kind::Splits,
            "Any%.practice.wsplit",
            "Any%.practice.lss",
            "Title=Practice\nFinish,0,10,10\n",
        ),
        (
            Kind::Layout,
            "Classic.lsl",
            "Classic.ls1l",
            "<Layout><Components><Component><Path>LiveSplit.Timer.dll</Path></Component></Components></Layout>",
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join(source_name);
        fs::write(&source, original).unwrap();
        let mut app = application(lang);
        app.open_document(kind, source.clone());
        assert!(!app.windows.has_dialogs());
        let window = app.windows.main_mut().unwrap();
        let step = match kind {
            Kind::Splits => window.save_splits(SplitsSave::Current),
            Kind::Layout => window.save_layout(),
        };
        let FileStep::Choose(chooser, file) = step else {
            panic!("saving an imported document requires a destination");
        };
        assert_eq!(chooser.directory.as_deref(), Some(directory.path()));
        assert_eq!(chooser.file_name.as_deref(), Some(suggested));
        let destination = chooser.directory.unwrap().join(chooser.file_name.unwrap());
        assert!(!destination.exists());
        app.finish_file_choice(
            MAIN_WINDOW_KEY,
            FilePurpose::Main(file, FileFollowUp::Nothing),
            FileChoice::Selected(destination.clone()),
        );

        assert!(!app.windows.has_dialogs());
        assert_eq!(fs::read(&source).unwrap(), original.as_bytes());
        let native = match kind {
            Kind::Splits => document::read_run(&destination).unwrap().1,
            Kind::Layout => document::read_layout(&destination).unwrap().1,
        };
        assert!(native);
        assert_eq!(
            app.windows
                .main()
                .unwrap()
                .file_chooser(file)
                .file_name
                .as_deref(),
            Some(suggested)
        );
    }
}

#[test]
fn first_save_uses_the_runs_extended_filename_until_a_destination_is_chosen() {
    let lang = Lang::English;
    let mut app = application(lang);
    let window = app.windows.main().unwrap();
    let save = MainWindowFile::SaveSplits(SplitsSave::Current);
    let timer = window.shared_timer();
    for (game, category, expected) in [
        ("", "", None),
        ("Celeste", "", Some("Celeste.lss")),
        ("", "Any%", Some("Any% (Classic).lss")),
        (
            "Celeste: Deluxe",
            "Any%",
            Some("Celeste Deluxe - Any% (Classic).lss"),
        ),
    ] {
        let mut run = default_run(lang);
        run.set_game_name(game);
        run.set_category_name(category);
        run.metadata_mut()
            .set_speedrun_com_variable("Mode", "Classic");
        timer.write().unwrap().set_run(run).unwrap();
        let chooser = window.file_chooser(save);
        assert_eq!(chooser.file_name.as_deref(), expected);
        assert_eq!(chooser.directory, None);
    }

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("practice.lss");
    let choose = |path| FilePurpose::Main(path, FileFollowUp::Nothing);
    app.finish_file_choice(
        MAIN_WINDOW_KEY,
        choose(save),
        FileChoice::CreateNew(path.clone()),
    );
    assert!(document::read_run(&path).unwrap().1);
    let window = app.windows.main().unwrap();
    assert_eq!(
        window.file_chooser(save).file_name.as_deref(),
        Some("practice.lss")
    );
    assert_eq!(app.config.read(|c| c.direct_splits_save_path()), Some(path));
}

#[test]
fn import_name_conflicts_leave_the_save_chooser_in_the_source_folder() {
    let directory = tempfile::tempdir().unwrap();
    let original = b"Title=Practice\nFinish,0,10,10\n";
    let native = directory.path().join("existing.lss");
    fs::write(&native, b"previous export").unwrap();
    for name in ["existing.wsplit", "disguised.LSS"] {
        let source = directory.path().join(name);
        fs::write(&source, original).unwrap();
        let mut app = application(Lang::English);
        app.open_document(Kind::Splits, source);
        let window = app.windows.main().unwrap();
        let chooser = window.file_chooser(MainWindowFile::SaveSplits(SplitsSave::Current));
        assert_eq!(chooser.directory.as_deref(), Some(directory.path()));
        assert_eq!(chooser.file_name, None);
        let open = window.file_chooser(MainWindowFile::Open(Kind::Splits));
        assert_eq!(open.file_name.as_deref(), Some(name));
    }
    assert_eq!(fs::read(native).unwrap(), b"previous export");
}

#[test]
fn only_open_choosers_suggest_the_last_file_after_startup_recovery() {
    let lang = Lang::English;
    let directory = tempfile::tempdir().unwrap();
    let splits = directory.path().join("missing.lss");
    let layout = directory.path().join("missing.ls1l");
    write_run(&splits, "Game");
    write_layout(&layout);
    let mut app = application(lang);
    app.open_document(Kind::Splits, splits.clone());
    app.open_document(Kind::Layout, layout.clone());
    fs::remove_file(&splits).unwrap();
    fs::remove_file(&layout).unwrap();
    app.config.update(|config| {
        let fallback = Timer::new(config.parse_run_or_default(lang)).unwrap();
        config.parse_layout_or_default(&fallback, lang);
    });

    let window = app.windows.main().unwrap();
    let menu = window.menu_state();
    assert!(menu.current_splits_path.is_none() && menu.current_layout_path.is_none());
    for (kind, save, name) in [
        (
            Kind::Splits,
            MainWindowFile::SaveSplits(SplitsSave::Current),
            "missing.lss",
        ),
        (Kind::Layout, MainWindowFile::SaveLayout, "missing.ls1l"),
    ] {
        let open = window.file_chooser(MainWindowFile::Open(kind));
        assert_eq!(open.directory.as_deref(), Some(directory.path()));
        assert_eq!(open.file_name.as_deref(), Some(name));
        assert!(window.file_chooser(save).file_name.is_none());
    }
}

#[test]
fn save_choosers_label_their_format_picker_in_the_users_language() {
    for &lang in SUPPORTED_LANGUAGES {
        let app = application(lang);
        let window = app.windows.main().unwrap();

        for file in [
            MainWindowFile::SaveSplits(SplitsSave::Current),
            MainWindowFile::SaveLayout,
        ] {
            assert_eq!(
                window.file_chooser(file).format_label.as_deref(),
                Some(resolve(Label::FileFormat, lang))
            );
        }

        assert_eq!(
            window
                .file_chooser(MainWindowFile::Open(Kind::Splits))
                .format_label,
            None
        );
    }
}

#[test]
fn choosing_splits_linked_to_the_default_layout_checks_before_reset() {
    use crate::app::operations::documents::tests::{game, modify_layout, write_linked_run};
    use livesplit_core::{Layout, TimerPhase, run::LinkedLayout};

    let fonts = FontContext::new(FontMgr::new());
    let dir = tempfile::tempdir().unwrap();
    let splits = dir.path().join("incoming.lss");
    let current = dir.path().join("current.lss");
    write_linked_run(&splits, "Incoming", Some(LinkedLayout::Default));
    for answer in [Label::Cancel, Label::No] {
        let mut app = application(Lang::English);
        write_linked_run(&current, "Current", None);
        app.open_document(Kind::Splits, current.clone());
        modify_layout(&app);
        let edited_count = app.shared_layout.settings().components.len();
        let timer = app.windows.main().unwrap().shared_timer();
        timer.write().unwrap().start().unwrap();
        timer.write().unwrap().split().unwrap();
        let open = || FilePurpose::Main(MainWindowFile::Open(Kind::Splits), FileFollowUp::Nothing);
        app.finish_file_choice(MAIN_WINDOW_KEY, open(), FileChoice::Cancelled);
        assert!(!app.windows.has_dialogs());
        assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);

        app.finish_file_choice(
            MAIN_WINDOW_KEY,
            open(),
            FileChoice::Selected(splits.clone()),
        );
        respond(&mut app, &fonts, Label::No); // Discard this attempt's times.
        respond(&mut app, &fonts, Label::Yes); // Save current splits.
        let key = question(&app);
        assert_eq!(
            app.windows.get_mut(key).unwrap().definition(None).title,
            resolve(Label::SaveLayoutQuestionTitle, Lang::English)
        );
        respond(&mut app, &fonts, answer);
        if matches!(answer, Label::Cancel) {
            assert_eq!(game(&app), "Current");
            assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
            assert!(timer.read().unwrap().run().has_been_modified());
            assert_eq!(app.shared_layout.settings().components.len(), edited_count);
            assert!(app.shared_layout.is_modified());
        } else {
            assert_eq!(game(&app), "Incoming");
            assert_eq!(
                timer.read().unwrap().current_phase(),
                TimerPhase::NotRunning
            );
            assert_eq!(
                app.shared_layout.settings().components.len(),
                Layout::default_layout(Lang::English).components.len()
            );
            assert!(!app.shared_layout.is_modified());
        }
    }
}

#[test]
fn an_open_command_waits_for_a_chosen_document_before_touching_the_timer() {
    let mut app = application(Lang::Dutch);
    let timer = app.windows.main().unwrap().shared_timer();
    timer.write().unwrap().start().unwrap();
    app.begin_main_window_workflow(MainWindowWorkflow::OpenSplits);
    // No native window is attached, so the chooser reports unavailability.
    // A save prompt here would mean Open inspected the live run too early.
    let key = question(&app);
    assert_eq!(
        app.windows.get_mut(key).unwrap().definition(None).title,
        resolve(Label::FileChooserFailedTitle, Lang::Dutch)
    );
    assert_eq!(
        timer.read().unwrap().current_phase(),
        livesplit_core::TimerPhase::Running
    );
}

// Check that a chooser keeps Space membership and restores the latest setting.
#[test]
fn pending_chooser_keeps_fullscreen_mode_while_lowering_and_restores_latest_setting() {
    for enabled in [false, true] {
        let mut app = application(Lang::English);
        app.config.update(|config| {
            let mut value = serde_json::to_value(&*config).unwrap();
            value["settings"]["always_on_top"] = enabled.into();
            *config = serde_json::from_value(value).unwrap();
        });
        let _runtime = open_chooser(&mut app, MAIN_WINDOW_KEY);
        let definitions = app.windows();
        let main = definitions
            .iter()
            .find(|window| window.key == MAIN_WINDOW_KEY)
            .unwrap();
        assert_eq!(main.window_level, WindowLevel::Normal);
        assert_eq!(
            main.fullscreen_mode,
            if enabled {
                FullscreenMode::Overlay
            } else {
                FullscreenMode::Disabled
            }
        );
        app.config.update(|config| {
            let mut value = serde_json::to_value(&*config).unwrap();
            value["settings"]["always_on_top"] = (!enabled).into();
            *config = serde_json::from_value(value).unwrap();
        });
        app.abandon_file_choice_of(MAIN_WINDOW_KEY);
        app.sync_main_window_dialog_state();
        let definitions = app.windows();
        let main = definitions
            .iter()
            .find(|window| window.key == MAIN_WINDOW_KEY)
            .unwrap();
        assert_eq!(
            main.fullscreen_mode,
            if enabled {
                FullscreenMode::Disabled
            } else {
                FullscreenMode::Overlay
            }
        );
        assert_eq!(
            main.window_level,
            if enabled {
                WindowLevel::Normal
            } else {
                WindowLevel::AlwaysOnTop
            }
        );
    }
}
