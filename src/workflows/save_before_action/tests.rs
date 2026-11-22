//! Workflow intent and ordering without windows, file dialogs or a timer backend.
//!
//! Each inspection receives a caller-owned snapshot, including changes made while
//! a question or save was active. Effects are observed, never executed here.

use crate::workflows::save_before_action::*;

fn inspect(mut step: WorkflowStep, state: MainWindowDialogState) -> WorkflowStep {
    loop {
        step = match step {
            WorkflowStep::CheckSplits(workflow) => workflow.check_splits(state, None),
            WorkflowStep::CheckLayout(workflow) => workflow.check_layout(state, false, None),
            other => return other,
        };
    }
}

#[track_caller]
fn question(step: WorkflowStep, state: MainWindowDialogState) -> WorkflowQuestion {
    let WorkflowStep::Question(question) = inspect(step, state) else {
        panic!("this workflow must ask before applying effects");
    };
    question
}

#[track_caller]
fn save(step: WorkflowStep, target: SaveTarget) -> WorkflowSave {
    let WorkflowStep::Save(save) = step else {
        panic!("the affirmative save response must issue a save effect");
    };

    assert_eq!(save.target(), target);
    save
}

fn confirmed_splits(times: AttemptTimes) -> SaveTarget {
    SaveTarget::Splits(SplitsSave::Confirmed(times, AttemptRevision::default()))
}

fn dirty() -> MainWindowDialogState {
    MainWindowDialogState {
        attempt: Default::default(),
        current_attempt_has_new_best_times: true,
        splits_modified: true,
        modified_layout: Some(Default::default()),
    }
}

#[test]
fn only_run_changing_questions_conflict_with_another_reset() {
    for (workflow, conflict) in [
        (MainWindowWorkflow::Reset, true),
        (MainWindowWorkflow::NewSplits, true),
        (MainWindowWorkflow::OpenSplits, true),
        (MainWindowWorkflow::Exit, true),
        (MainWindowWorkflow::NewLayout, false),
        (MainWindowWorkflow::OpenLayout, false),
    ] {
        assert_eq!(
            question(workflow.begin(None, dirty()), dirty()).conflicts_with_reset(),
            conflict
        );
    }

    // Saving a layout on Exit is still part of the run-changing workflow.
    // The same question for New/Open Layout can safely coexist with a reset.
    let layout_only_dirty = MainWindowDialogState {
        modified_layout: Some(Default::default()),
        ..Default::default()
    };

    let exit = question(
        MainWindowWorkflow::Exit.begin(Some(false), layout_only_dirty),
        layout_only_dirty,
    );

    assert!(matches!(exit, WorkflowQuestion::SaveLayout(_)));
    assert!(exit.conflicts_with_reset());
}

#[test]
fn saving_a_new_layout_link_only_rechecks_splits_for_run_replacement() {
    for workflow in [
        MainWindowWorkflow::NewLayout,
        MainWindowWorkflow::OpenLayout,
    ] {
        let save = save(
            question(workflow.begin(None, dirty()), dirty()).answer(WorkflowAnswer::Yes),
            SaveTarget::Layout,
        );
        let after_save = MainWindowDialogState {
            modified_layout: None,
            ..dirty()
        };
        assert!(
            matches!(inspect(save.after_layout_relink(), after_save), WorkflowStep::Finish(action) if action == workflow)
        );
    }
}

#[test]
fn exit_saves_both_files_before_reset_and_retains_the_update_times_choice() {
    for answer in [WorkflowAnswer::Yes, WorkflowAnswer::No] {
        let initial = dirty();
        let update_times = question(MainWindowWorkflow::Exit.begin(None, initial), initial);
        assert!(matches!(update_times, WorkflowQuestion::UpdateTimes(_)));
        let splits = question(update_times.answer(answer), initial);
        assert!(matches!(splits, WorkflowQuestion::SaveSplits(_)));
        let expected_times = if matches!(answer, WorkflowAnswer::Yes) {
            AttemptTimes::Include
        } else {
            AttemptTimes::Discard
        };
        let save_splits = save(
            splits.answer(WorkflowAnswer::Yes),
            confirmed_splits(expected_times),
        );
        assert!(save_splits.requested());
        let after_splits = save_splits.complete(true).unwrap();
        let layout = question(after_splits, initial);
        assert!(matches!(layout, WorkflowQuestion::SaveLayout(_)));
        let save_layout = save(layout.answer(WorkflowAnswer::Yes), SaveTarget::Layout);
        assert!(save_layout.requested());
        let WorkflowStep::Reset(reset) = save_layout.complete(true).unwrap() else {
            panic!("both successful saves must precede the single reset");
        };

        assert_eq!(reset.update_times(), matches!(answer, WorkflowAnswer::Yes));
        assert!(!reset.save_on_reset_applies());
        assert!(matches!(
            reset.complete(),
            WorkflowStep::Finish(MainWindowWorkflow::Exit)
        ));
    }
}

#[test]
fn either_failed_or_cancelled_save_stops_before_reset_and_final_action() {
    let state = dirty();
    let splits = question(MainWindowWorkflow::Exit.begin(Some(false), state), state);

    let save_splits = save(
        splits.clone().answer(WorkflowAnswer::Yes),
        confirmed_splits(AttemptTimes::Discard),
    );

    assert!(save_splits.complete(false).is_none());
    let next = save(
        splits.answer(WorkflowAnswer::No),
        confirmed_splits(AttemptTimes::Discard),
    )
    .complete(true)
    .unwrap();
    let layout = question(next, state);

    assert!(
        save(layout.answer(WorkflowAnswer::Yes), SaveTarget::Layout)
            .complete(false)
            .is_none()
    );
}

#[test]
fn cancellation_completes_only_the_update_times_question() {
    let state = dirty();
    assert!(matches!(
        question(MainWindowWorkflow::Exit.begin(None, state), state).answer(WorkflowAnswer::Cancel),
        WorkflowStep::CancelReset
    ));
    let splits = question(MainWindowWorkflow::Exit.begin(Some(true), state), state);
    assert!(matches!(
        splits.clone().answer(WorkflowAnswer::Cancel),
        WorkflowStep::Stop
    ));
    let next = save(
        splits.answer(WorkflowAnswer::No),
        confirmed_splits(AttemptTimes::Include),
    )
    .complete(true)
    .unwrap();
    assert!(matches!(
        question(next, state).answer(WorkflowAnswer::Cancel),
        WorkflowStep::Stop
    ));
}

#[test]
fn no_skips_writing_but_still_advances_both_save_stages() {
    let state = dirty();
    let splits = question(MainWindowWorkflow::Exit.begin(Some(false), state), state);
    let skipped = save(
        splits.answer(WorkflowAnswer::No),
        confirmed_splits(AttemptTimes::Discard),
    );
    assert!(!skipped.requested());
    // No save result is required when the user declined writing the file.
    let layout = question(skipped.complete(false).unwrap(), state);
    let skipped = save(layout.answer(WorkflowAnswer::No), SaveTarget::Layout);
    assert!(!skipped.requested());
    assert!(matches!(
        skipped.complete(false),
        Some(WorkflowStep::Reset(_))
    ));
}

#[test]
fn inspections_observe_changes_during_the_previous_question_or_save() {
    let initial = MainWindowDialogState {
        current_attempt_has_new_best_times: true,
        ..Default::default()
    };

    let update = question(MainWindowWorkflow::Exit.begin(None, initial), initial);

    let after_question = MainWindowDialogState {
        splits_modified: true,
        ..Default::default()
    };

    let splits = question(update.answer(WorkflowAnswer::Yes), after_question);
    assert!(matches!(splits, WorkflowQuestion::SaveSplits(_)));

    let after_save = MainWindowDialogState {
        modified_layout: Some(Default::default()),
        ..Default::default()
    };

    let next = save(
        splits.answer(WorkflowAnswer::Yes),
        confirmed_splits(AttemptTimes::Include),
    )
    .complete(true)
    .unwrap();
    assert!(matches!(
        question(next, after_save),
        WorkflowQuestion::SaveLayout(_)
    ));
}

#[test]
fn each_action_checks_only_the_files_it_replaces_and_resets_only_when_required() {
    for (workflow, expected_splits, expected_layout, expected_reset) in [
        (MainWindowWorkflow::Reset, false, false, true),
        (MainWindowWorkflow::NewSplits, true, false, true),
        (MainWindowWorkflow::OpenSplits, true, false, true),
        (MainWindowWorkflow::NewLayout, false, true, false),
        (MainWindowWorkflow::OpenLayout, false, true, false),
        (MainWindowWorkflow::Exit, true, true, true),
    ] {
        let state = dirty();
        let mut step = inspect(workflow.begin(Some(false), state), state);

        if expected_splits {
            let WorkflowStep::Question(WorkflowQuestion::SaveSplits(prepared)) = step else {
                panic!("replacing dirty splits must ask to save them");
            };

            step = inspect(
                save(
                    WorkflowQuestion::SaveSplits(prepared).answer(WorkflowAnswer::No),
                    confirmed_splits(AttemptTimes::Discard),
                )
                .complete(true)
                .unwrap(),
                state,
            );
        }

        if expected_layout {
            let WorkflowStep::Question(WorkflowQuestion::SaveLayout(prepared)) = step else {
                panic!("replacing a dirty layout must ask to save it");
            };
            step = save(
                WorkflowQuestion::SaveLayout(prepared).answer(WorkflowAnswer::No),
                SaveTarget::Layout,
            )
            .complete(true)
            .unwrap();
        }

        if expected_reset {
            let WorkflowStep::Reset(reset) = step else {
                panic!("this action must reset before replacing content or closing");
            };

            assert!(!reset.update_times());

            assert_eq!(
                reset.save_on_reset_applies(),
                workflow == MainWindowWorkflow::Reset
            );

            step = reset.complete();
        }

        assert!(matches!(step, WorkflowStep::Finish(final_action) if final_action == workflow));
    }
}

#[test]
fn explicit_update_times_bypasses_confirmation_and_missing_choice_defaults_to_true() {
    for (choice, has_best_times, expected) in [
        (None, false, true),
        (Some(false), true, false),
        (Some(true), true, true),
    ] {
        let state = MainWindowDialogState {
            current_attempt_has_new_best_times: has_best_times,
            ..Default::default()
        };

        let WorkflowStep::Reset(reset) =
            inspect(MainWindowWorkflow::Reset.begin(choice, state), state)
        else {
            panic!("an explicit choice or an unchanged attempt needs no question");
        };

        assert_eq!(reset.update_times(), expected);
        assert!(reset.save_on_reset_applies());
        assert!(matches!(
            reset.complete(),
            WorkflowStep::Finish(MainWindowWorkflow::Reset)
        ));
    }

    for workflow in [
        MainWindowWorkflow::NewLayout,
        MainWindowWorkflow::OpenLayout,
    ] {
        assert!(matches!(
            inspect(workflow.begin(None, dirty()), dirty()),
            WorkflowStep::Question(WorkflowQuestion::SaveLayout(_))
        ));
    }
}
