//! Application menu policy without widgets, native menus or command effects.
//! Fixtures provide immutable run snapshots; tests never initialize hotkeys.

use crate::{application_menu::*, localization::SUPPORTED_LANGUAGES};

/// Immutable fixture shared with the popup adapter's windowless rendering tests.
pub fn snapshot(phase: TimerPhase, index: Option<usize>, segment_count: usize) -> State {
    State {
        current_phase: phase,
        current_split_index: index,
        segment_count,
        current_comparison: "authored.β".to_owned(),
        comparisons: Vec::new(),
        current_timing_method: TimingMethod::RealTime,
        splits_modified: false,
        layout_modified: false,
    }
}

#[test]
fn command_descriptions_localize_labels_and_explain_disabled_editing() {
    let commands = [
        (Command::EditSplits, Label::Edit),
        (Command::NewSplits, Label::New),
        (Command::OpenSplits, Label::Open),
        (Command::SaveSplits, Label::Save),
        (Command::SaveSplitsAs, Label::SaveAs),
        (Command::EditLayout, Label::Edit),
        (Command::NewLayout, Label::New),
        (Command::OpenLayout, Label::Open),
        (Command::SaveLayout, Label::Save),
        (Command::SaveLayoutAs, Label::SaveAs),
        (Command::StartTimer, Label::StartTimer),
        (Command::Split, Label::Split),
        (Command::Reset, Label::Reset),
        (Command::UndoSplit, Label::UndoSplit),
        (Command::SkipSplit, Label::SkipSplit),
        (Command::UndoAllPauses, Label::UndoAllPauses),
        (Command::Settings, Label::Settings),
        (Command::About, Label::About),
        (Command::Exit, Label::Exit),
    ];

    for &lang in SUPPORTED_LANGUAGES {
        for phase in [
            TimerPhase::NotRunning,
            TimerPhase::Running,
            TimerPhase::Paused,
            TimerPhase::Ended,
        ] {
            let state = snapshot(phase, Some(0), 2);

            for (command, label) in commands {
                let description = state.describe(command, lang).unwrap();
                assert_eq!(description.command, command);
                assert_eq!(description.label, resolve(label, lang));
                assert!(!description.selected);

                assert_eq!(
                    description.disabled_reason,
                    (command == Command::EditSplits && phase != TimerPhase::NotRunning)
                        .then(|| resolve(Label::EditWhileRunningError, lang)),
                );
            }

            let pause = state.describe(Command::TogglePause, lang).unwrap();

            assert_eq!(
                pause.label,
                resolve(
                    if phase == TimerPhase::Paused {
                        Label::Resume
                    } else {
                        Label::Pause
                    },
                    lang,
                ),
            );

            assert_eq!(
                pause.enabled,
                matches!(phase, TimerPhase::Running | TimerPhase::Paused)
            );

            assert_eq!(
                state.describe(Command::StartTimer, lang).unwrap().enabled,
                phase == TimerPhase::NotRunning
            );

            if phase == TimerPhase::NotRunning {
                // A menu bar can keep these items visible while the popup shows
                // only Start. Their availability must not depend on rendering.
                for command in [Command::Reset, Command::UndoAllPauses, Command::Split] {
                    assert!(!state.describe(command, lang).unwrap().enabled);
                }
            }
        }
    }
}

#[test]
fn comparison_names_and_choice_state_remain_owned_by_the_snapshot() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.comparisons = vec!["authored.β".to_owned(), "authored.比較".to_owned()];

    for &lang in SUPPORTED_LANGUAGES {
        for selected in 0..state.comparisons.len() {
            state.current_comparison = state.comparisons[selected].clone();

            for (index, name) in state.comparisons.iter().enumerate() {
                let description = state.describe(Command::SetComparison(index), lang).unwrap();
                assert_eq!(description.command, Command::SetComparison(index));
                assert_eq!(description.label, name);
                assert!(description.enabled);
                assert_eq!(description.selected, index == selected);
                assert!(description.disabled_reason.is_none());
            }
        }

        assert!(
            state
                .describe(Command::SetComparison(state.comparisons.len()), lang)
                .is_none()
        );

        assert!(
            state
                .describe(Command::SetComparison(usize::MAX), lang)
                .is_none()
        );

        for selected in [TimingMethod::RealTime, TimingMethod::GameTime] {
            state.current_timing_method = selected;

            for (method, label) in [
                (TimingMethod::RealTime, Label::RealTime),
                (TimingMethod::GameTime, Label::GameTime),
            ] {
                let description = state
                    .describe(Command::SetTimingMethod(method), lang)
                    .unwrap();
                assert_eq!(description.label, resolve(label, lang));
                assert!(description.enabled);
                assert_eq!(description.selected, method == selected);
                assert!(description.disabled_reason.is_none());
            }
        }
    }
}

#[test]
fn timer_policy_preserves_first_last_paused_and_ended_control_availability() {
    assert!(matches!(
        snapshot(TimerPhase::NotRunning, None, 0).timer_menu(Lang::English),
        TimerMenu::Start
    ));

    for (phase, index, count, enabled, pause) in [
        (
            TimerPhase::Running,
            Some(0),
            1,
            [true, false, true, true, false, true],
            TimerControl::Pause,
        ),
        (
            TimerPhase::Running,
            Some(0),
            3,
            [true, false, true, true, true, true],
            TimerControl::Pause,
        ),
        (
            TimerPhase::Running,
            Some(1),
            3,
            [true, true, true, true, true, true],
            TimerControl::Pause,
        ),
        (
            TimerPhase::Running,
            Some(2),
            3,
            [true, true, true, true, false, true],
            TimerControl::Pause,
        ),
        (
            TimerPhase::Paused,
            Some(0),
            3,
            [false, false, true, true, true, true],
            TimerControl::Resume,
        ),
        (
            TimerPhase::Paused,
            Some(2),
            3,
            [false, true, true, true, false, true],
            TimerControl::Resume,
        ),
        (
            TimerPhase::Ended,
            None,
            3,
            [false, true, false, true, false, true],
            TimerControl::Pause,
        ),
    ] {
        let TimerMenu::Controls(buttons) = snapshot(phase, index, count).timer_menu(Lang::English)
        else {
            panic!("active attempts expose their controls");
        };

        assert_eq!(buttons.map(|button| button.enabled), enabled);
        assert_eq!(buttons[2].control, pause);

        // Assert semantic commands independently of the presentation adapter's
        // local ID assignment, including the shared Pause/Resume command.
        assert_eq!(
            buttons.map(|button| button.control.action()),
            [
                Command::Split,
                Command::UndoSplit,
                Command::TogglePause,
                Command::Reset,
                Command::SkipSplit,
                Command::UndoAllPauses
            ]
        );
    }
}

#[test]
fn file_policy_keeps_targets_dirty_state_and_commands_independent() {
    use Command::*;

    for phase in [
        TimerPhase::NotRunning,
        TimerPhase::Running,
        TimerPhase::Paused,
        TimerPhase::Ended,
    ] {
        for (splits_dirty, layout_dirty) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut state = snapshot(phase, None, 2);
            state.splits_modified = splits_dirty;
            state.layout_modified = layout_dirty;
            let [splits, layout] = state.file_menus();
            assert_eq!(splits.target, FileTarget::Splits);
            assert_eq!(layout.target, FileTarget::Layout);
            assert_eq!(splits.dirty, splits_dirty);
            assert_eq!(layout.dirty, layout_dirty);

            for (menu, expected_actions) in [
                (
                    splits,
                    [EditSplits, NewSplits, OpenSplits, SaveSplits, SaveSplitsAs],
                ),
                (
                    layout,
                    [EditLayout, NewLayout, OpenLayout, SaveLayout, SaveLayoutAs],
                ),
            ] {
                for (operation, expected_action) in
                    FileOperation::ORDER.into_iter().zip(expected_actions)
                {
                    let command = menu.command(operation);
                    assert_eq!(command, expected_action);
                    let description = state.describe(command, Lang::English).unwrap();

                    assert_eq!(
                        description.enabled,
                        menu.target == FileTarget::Layout
                            || operation != FileOperation::Edit
                            || phase == TimerPhase::NotRunning
                    );
                }
            }
        }
    }
}
