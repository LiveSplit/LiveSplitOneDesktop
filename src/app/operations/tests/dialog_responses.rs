//! Windowless dialog decisions crossing the typed application boundary.
//!
//! Real content supplies actions; instance-local fixtures observe reset completion,
//! failed-save guards and prompt validation without persistence or native windows.
//! The absent main window makes save actions fail before reaching any file dialog.

use crate::{
    app::{
        LiveSplitOne,
        tests::support::{
            activate,
            windowless::{add_dialog, application, open_editor},
        },
    },
    localization::{self, Label},
    storage::config::Config,
    timer::commands::ResetRequestCompletion,
    ui::{
        commands::{
            DialogButtonConfig, DialogButtonLabel, DialogContinuation, MainWindowWorkflowResponse,
            PromptDialogConfig, QuestionDialogConfig, SplitsEditorWindowCommand,
            TextPromptDialogConfig, TextPromptSubmit, WorkflowCompletion,
        },
        windows::SPLITS_EDITOR_WINDOW_KEY,
    },
    workflows::save_before_action::{
        MainWindowDialogState, MainWindowWorkflow, WorkflowAnswer, WorkflowQuestion, WorkflowStep,
    },
};
use livesplit_core::{Run, Segment, TimeSpan, event};
use livesplit_gui::{
    FontContext, WindowKey,
    accesskit::{Action, ActionData, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
    input::{KeyEvent, NamedKey},
    widgets::{Event, Update},
};
use std::{
    assert_matches,
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
};

// Text-prompt logical bounds match its production definition; no surface is used.
const PROMPT_WIDTH: f32 = 420.0;
const PROMPT_HEIGHT: f32 = 200.0;

fn completion_result(
    completion: &mut (impl Future<Output = event::Result> + Unpin),
) -> Poll<event::Result> {
    Pin::new(completion).poll(&mut Context::from_waker(Waker::noop()))
}

fn workflow(step: WorkflowStep, completion: ResetRequestCompletion) -> DialogContinuation {
    DialogContinuation::ContinueMainWindowWorkflow(MainWindowWorkflowResponse {
        step,
        completion: WorkflowCompletion::Reset(completion),
    })
}

#[track_caller]
fn question(
    app: &mut LiveSplitOne,
    label: DialogButtonLabel,
    next: DialogContinuation,
) -> WindowKey {
    let owner = add_dialog(app);

    app.open_question_dialog(
        owner,
        QuestionDialogConfig {
            title: "fixture.question".into(),
            description: "fixture.description".into(),
            buttons: vec![DialogButtonConfig::new(label, Some(next))],
            default_button: 0,
            cancel_button: Some(0),
        },
    )
    .expect("the dialog's owner is open")
}

#[test]
fn cancelling_a_workflow_dismisses_its_question_and_completes_the_reset_request() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());
    let (completion, mut result) = ResetRequestCompletion::pair();

    let dialog = question(
        &mut app,
        DialogButtonLabel::Cancel,
        workflow(WorkflowStep::CancelReset, completion),
    );

    assert!(completion_result(&mut result).is_pending());
    activate(&mut app, &fonts, dialog, Label::Cancel);
    assert!(!app.windows.contains(dialog));
    assert_matches!(
        completion_result(&mut result),
        Poll::Ready(Err(event::Error::RunnerDecidedAgainstReset))
    );
}

#[test]
fn failed_splits_and_layout_saves_stop_before_reset_or_redraw_publication() {
    let fonts = FontContext::new(FontMgr::new());

    for save_layout in [false, true] {
        let mut app = application(Config::default());
        let (completion, mut result) = ResetRequestCompletion::pair();
        let WorkflowStep::CheckSplits(prepared) =
            MainWindowWorkflow::Exit.begin(MainWindowDialogState::default())
        else {
            panic!("an idle timer should continue to file decisions");
        };

        let workflow_question = if save_layout {
            WorkflowQuestion::SaveLayout(prepared)
        } else {
            WorkflowQuestion::SaveSplits(prepared)
        };

        let continuation = workflow(workflow_question.answer(WorkflowAnswer::Yes), completion);

        let dialog = question(&mut app, DialogButtonLabel::Yes, continuation);
        activate(&mut app, &fonts, dialog, Label::Yes);
        assert!(!app.windows.contains(dialog));
        // A reset that reached the missing main window would return Unsupported.
        // The failed save instead abandoned the continuation before any reset.
        assert_eq!(
            completion_result(&mut result),
            Poll::Ready(Err(event::Error::RunnerDecidedAgainstReset))
        );
        assert!(!app.global_redraw_requested);
    }
}

#[test]
fn declining_save_still_redraws_and_reaches_the_actual_reset_result() {
    let fonts = FontContext::new(FontMgr::new());

    for save_layout in [false, true] {
        let mut app = application(Config::default());
        let (completion, mut result) = ResetRequestCompletion::pair();
        let WorkflowStep::CheckSplits(prepared) =
            MainWindowWorkflow::Exit.begin(MainWindowDialogState::default())
        else {
            panic!("an idle timer should continue to file decisions");
        };

        let workflow_question = if save_layout {
            WorkflowQuestion::SaveLayout(prepared)
        } else {
            WorkflowQuestion::SaveSplits(prepared)
        };

        let dialog = question(
            &mut app,
            DialogButtonLabel::No,
            workflow(workflow_question.answer(WorkflowAnswer::No), completion),
        );

        activate(&mut app, &fonts, dialog, Label::No);
        assert!(!app.windows.contains(dialog));
        assert!(app.global_redraw_requested);
        // The absent main window rejects the reset. That exact event, rather
        // than a file-save result, must reach the queued request's completion.
        assert_matches!(
            completion_result(&mut result),
            Poll::Ready(Err(event::Error::Unsupported))
        );
    }
}

#[test]
fn queued_reset_without_confirmation_completes_without_spurious_redraw() {
    let mut app = application(Config::default());
    let (completion, mut result) = ResetRequestCompletion::pair();
    app.begin_main_window_reset(Default::default(), completion);
    assert_matches!(
        completion_result(&mut result),
        Poll::Ready(Err(event::Error::Unsupported))
    );
    assert!(!app.windows.has_dialogs());
    assert!(!app.global_redraw_requested);
}

#[track_caller]
fn prompt_action(
    app: &mut LiveSplitOne,
    fonts: &FontContext,
    key: WindowKey,
    role: Role,
    action: Action,
    data: Option<ActionData>,
) {
    let (tree, paths) = app
        .windows
        .get_mut(key)
        .expect("the prompt is open")
        .accessibility_tree("fixture", fonts, PROMPT_WIDTH, PROMPT_HEIGHT)
        .expect("the prompt lays out without a native surface")
        .into_parts();
    let input = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == role)
        .expect("the prompt exposes the expected field")
        .0;

    livesplit_gui::dispatch_accessibility_action(
        app,
        key,
        &paths[&input],
        &ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: input,
            data,
        },
    );
}

#[test]
fn prompt_validation_retains_its_owner_and_success_commits_the_edited_value() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    open_editor(&mut app, run);
    let existing = app
        .windows
        .splits_editor()
        .expect("the fixture opened the editor")
        .run()
        .comparisons()
        .next()
        .expect("a run always exposes its built-in comparison")
        .to_owned();
    app.apply_update(Update::with_message(
        SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(
            TextPromptDialogConfig {
                title: "fixture.prompt".into(),
                description: "fixture.description".into(),
                label: "fixture.input".into(),
                default_value: existing,
                confirm_label: localization::resolve(Label::Add, app.ui_state.effective_language())
                    .into(),
                submit: TextPromptSubmit::Add,
            },
        )),
    ));
    let prompt = app
        .windows
        .newest_dialog_of(SPLITS_EDITOR_WINDOW_KEY)
        .expect("the splits editor owns the prompt it asked for");

    activate(&mut app, &fonts, prompt, Label::Add);
    let error = app
        .windows
        .newest_dialog_of(prompt)
        .expect("the prompt owns the error about its value");
    assert!(app.windows.contains(prompt));
    activate(&mut app, &fonts, error, Label::Ok);
    assert!(!app.windows.contains(error));
    assert!(app.windows.contains(prompt));

    const NEW_COMPARISON: &str = "fixture.new-comparison";
    prompt_action(
        &mut app,
        &fonts,
        prompt,
        Role::TextInput,
        Action::SetValue,
        Some(ActionData::Value(NEW_COMPARISON.into())),
    );
    activate(&mut app, &fonts, prompt, Label::Add);
    assert!(!app.windows.contains(prompt));
    assert!(!app.windows.has_dialogs());
    assert!(app.windows.ownership().is_empty());

    assert!(
        app.windows
            .splits_editor()
            .expect("submitting a comparison retains its editor")
            .run()
            .comparisons()
            .any(|name| name == NEW_COMPARISON)
    );
}

#[test]
fn copy_comparison_uses_only_the_confirmed_dropdown_selection() {
    const SOURCE: &str = "  Route β  ";
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    run.add_custom_comparison(SOURCE).unwrap();
    let time = Some(TimeSpan::from_seconds(17.0));
    run.segment_mut(0).comparison_mut(SOURCE).real_time = time;
    let comparisons: Vec<_> = run.comparisons().map(str::to_owned).collect();
    open_editor(&mut app, run);
    let copy = format!("{SOURCE}{}", app.ui_state.resolve(Label::CopySuffix));

    for confirm in [false, true] {
        app.handle_splits_editor_command(SplitsEditorWindowCommand::OpenPromptDialog(
            PromptDialogConfig::CopyComparison {
                comparisons: comparisons.clone(),
            },
        ));
        let prompt = app
            .windows
            .newest_dialog_of(SPLITS_EDITOR_WINDOW_KEY)
            .expect("the splits editor owns the prompt it asked for");
        prompt_action(
            &mut app,
            &fonts,
            prompt,
            Role::ComboBox,
            Action::Focus,
            None,
        );
        for _ in 0..comparisons.iter().position(|name| name == SOURCE).unwrap() {
            livesplit_gui::dispatch_window_event(
                &mut app,
                prompt,
                Event::KeyboardInput(&KeyEvent::press_for_tests(NamedKey::ArrowDown)),
            );
        }
        activate(
            &mut app,
            &fonts,
            prompt,
            if confirm {
                Label::CopyAction
            } else {
                Label::Cancel
            },
        );

        assert!(!app.windows.contains(prompt));
        let run = app.windows.splits_editor().unwrap().run();
        assert_eq!(run.custom_comparisons().contains(&copy), confirm);
        if confirm {
            assert_eq!(run.segment(0).comparison(&copy).real_time, time);
        }
    }
}
