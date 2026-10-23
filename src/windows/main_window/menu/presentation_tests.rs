//! Pure menu construction with saved-language policy and supplied run state.
//! Native popup creation, hotkeys, timer commands and persistence stay outside.

use crate::{
    application_menu::*,
    config::Config,
    localization::{self, AutomaticLanguage, Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    windows::{
        MainWindowDialogState,
        main_window::{MainWindow, menu::presentation::build_main_window_menu_entries},
    },
};
use livesplit_core::{Lang, TimingMethod, timing::TimerPhase};
use livesplit_gui::{
    icons::{
        ARROW_DOWN_ICON, ARROW_UP_ICON, FILLED_PAUSE_ICON, FILLED_PLAY_ICON, FILLED_SQUARE_ICON,
        FOLDER_OPEN_ICON, INFO_ICON, LAYERS_ICON, LIST_ICON, LOG_OUT_ICON, PLUS_ICON, SAVE_ICON,
        SEARCH_ICON, SETTINGS_ICON, SPLIT_ICON, SQUARE_PEN_ICON, UNDO_ALL_PAUSES_ICON,
    },
    widgets::{IconDefinition, PopupMenuActionMap, PopupMenuEntry},
};
use std::{collections::BTreeSet, iter};

fn id(actions: &PopupMenuActionMap<Command>, target: Command) -> usize {
    let mut id = 0;

    while let Some(action) = actions.get(id) {
        if *action == target {
            return id;
        }
        id += 1;
    }

    panic!("the menu contains the expected typed action: {target:?}");
}

fn action<'a>(
    entries: &'a [PopupMenuEntry],
    actions: &PopupMenuActionMap<Command>,
    target: Command,
) -> &'a PopupMenuEntry {
    find_action(entries, id(actions, target)).expect("the menu contains the expected action ID")
}

fn find_action(entries: &[PopupMenuEntry], target: usize) -> Option<&PopupMenuEntry> {
    entries.iter().find_map(|entry| match entry {
        PopupMenuEntry::Action { id, .. } if *id == target => Some(entry),
        PopupMenuEntry::Submenu { entries, .. } => find_action(entries, target),
        _ => None,
    })
}

#[test]
fn saved_menu_language_preserves_timer_controls_comparisons_and_dirty_indicators() {
    let mut preview = LiveLanguage::new(Lang::Japanese);
    // Context menus deliberately use the saved selection even during preview.
    // Native opening uses this same configured-language projection.
    let automatic = AutomaticLanguage::new(|| Lang::German);

    for selected in iter::once(None).chain(SUPPORTED_LANGUAGES.iter().copied().map(Some)) {
        let saved = selected.unwrap_or(Lang::German);
        let config: Config = match selected {
            Some(lang) => serde_yaml::from_str(&format!(
                "general:\n  lang: {}\n",
                localization::locale(lang)
            ))
            .expect("the fixture contains a supported saved language"),
            None => Config::default(),
        };

        preview.set(if localization::locale(saved) == "de" {
            Lang::Japanese
        } else {
            Lang::German
        });
        assert_ne!(
            localization::locale(preview.reader().get()),
            localization::locale(saved)
        );

        for (phase, index, enabled) in [
            (TimerPhase::NotRunning, None, None),
            (
                TimerPhase::Running,
                Some(0),
                Some([true, false, true, true, true, true]),
            ),
            (
                TimerPhase::Paused,
                Some(1),
                Some([false, true, true, true, false, true]),
            ),
            (
                TimerPhase::Ended,
                None,
                Some([false, true, false, true, false, true]),
            ),
        ] {
            let comparisons = ["fixture.β".to_owned(), "fixture.中".to_owned()];
            let state = State {
                current_phase: phase,
                current_split_index: index,
                segment_count: 2,
                current_comparison: comparisons[1].clone(),
                comparisons: comparisons.to_vec(),
                current_timing_method: TimingMethod::GameTime,
            };

            let (entries, actions) = build_main_window_menu_entries(
                &state,
                MainWindowDialogState {
                    current_attempt_has_new_best_times: false,
                    splits_modified: true,
                    layout_modified: false,
                },
                MainWindow::configured_language(&config, &automatic),
            );
            assert!(
                matches!(action(&entries, &actions, Command::Settings), PopupMenuEntry::Action {label, ..} if label == resolve(Label::Settings, saved))
            );
            assert!(
                matches!(action(&entries, &actions, Command::EditSplits), PopupMenuEntry::Action {enabled, label, ..} if *enabled == (phase == TimerPhase::NotRunning) && label == resolve(Label::Edit, saved))
            );

            for (index, name) in comparisons.iter().enumerate() {
                assert!(
                    matches!(action(&entries, &actions, Command::SetComparison(index)), PopupMenuEntry::Action {label, active, ..} if label == name && *active == (index == 1))
                );
            }

            assert!(entries.iter().any(|entry| matches!(entry, PopupMenuEntry::Submenu {label, dirty: true, ..} if label == resolve(Label::Splits, saved))));
            assert!(entries.iter().any(|entry| matches!(entry, PopupMenuEntry::Submenu {label, dirty: false, ..} if label == resolve(Label::Layout, saved))));
            assert!(entries.iter().any(|entry| matches!(entry, PopupMenuEntry::Toggle {left_id, right_id, left_label, right_label, selected_right: true} if actions.get(*left_id) == Some(&Command::SetTimingMethod(TimingMethod::RealTime)) && actions.get(*right_id) == Some(&Command::SetTimingMethod(TimingMethod::GameTime)) && left_label == resolve(Label::RealTime, saved) && right_label == resolve(Label::GameTime, saved))));

            if let Some(expected_enabled) = enabled {
                let PopupMenuEntry::ButtonGrid { buttons, .. } = &entries[0] else {
                    panic!("active attempts expose the timer control grid")
                };

                assert_eq!(
                    buttons
                        .iter()
                        .map(|button| button.enabled)
                        .collect::<Vec<_>>(),
                    expected_enabled
                );
                assert_eq!(
                    buttons
                        .iter()
                        .map(|button| actions.get(button.id).copied())
                        .collect::<Vec<_>>(),
                    [
                        Command::Split,
                        Command::UndoSplit,
                        Command::TogglePause,
                        Command::Reset,
                        Command::SkipSplit,
                        Command::UndoAllPauses
                    ]
                    .map(Some)
                );
                assert_eq!(
                    buttons[2].tooltip,
                    Some(resolve(
                        if phase == TimerPhase::Paused {
                            Label::Resume
                        } else {
                            Label::Pause
                        },
                        saved
                    ))
                );
            } else {
                assert!(
                    matches!(action(&entries, &actions, Command::StartTimer), PopupMenuEntry::Action {label, enabled: true, ..} if label == resolve(Label::StartTimer, saved))
                );
            }
        }
    }
}

fn snapshot(phase: TimerPhase, index: Option<usize>, segment_count: usize) -> State {
    State {
        current_phase: phase,
        current_split_index: index,
        segment_count,
        current_comparison: "authored.β".to_owned(),
        comparisons: Vec::new(),
        current_timing_method: TimingMethod::RealTime,
    }
}

#[test]
fn large_comparison_lists_keep_every_action_distinct_from_timer_and_file_commands() {
    // Cross both old arithmetic boundaries, including the former Real/Game Time
    // collisions at comparison positions 1,000 and 1,001.
    const COMPARISON_COUNT: usize = 2_005;
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.comparisons = (0..COMPARISON_COUNT)
        .map(|index| format!("fixture.比較.{index}"))
        .collect();
    state.current_comparison = state.comparisons[1_000].clone();
    let (entries, actions) =
        build_main_window_menu_entries(&state, MainWindowDialogState::default(), Lang::Japanese);
    let comparisons = entries
        .iter()
        .find_map(|entry| match entry {
            PopupMenuEntry::Submenu { entries, .. } if entries.len() == COMPARISON_COUNT => {
                Some(entries)
            }
            _ => None,
        })
        .expect("the menu captures the complete comparison list");
    let mut unique = BTreeSet::new();

    for (index, entry) in comparisons.iter().enumerate() {
        let PopupMenuEntry::Action { id, label, .. } = entry else {
            panic!("comparisons are actions");
        };

        assert!(unique.insert(*id));
        assert_eq!(label, &state.comparisons[index]);
        assert_eq!(actions.get(*id), Some(&Command::SetComparison(index)));
    }

    for command in [
        Command::StartTimer,
        Command::Settings,
        Command::SaveSplits,
        Command::SaveLayout,
        Command::SetTimingMethod(TimingMethod::RealTime),
        Command::SetTimingMethod(TimingMethod::GameTime),
    ] {
        let command_id = id(&actions, command);
        assert!(!unique.contains(&command_id));
        assert_eq!(actions.get(command_id), Some(&command));
    }

    assert_eq!(actions.get(usize::MAX), None);
}

#[test]
fn timer_policy_preserves_first_last_paused_and_ended_control_availability() {
    assert!(matches!(
        snapshot(TimerPhase::NotRunning, None, 0).timer_menu(),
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
        let TimerMenu::Controls(buttons) = snapshot(phase, index, count).timer_menu() else {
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
            let [splits, layout] = snapshot(phase, None, 2).file_menus(splits_dirty, layout_dirty);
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
                    assert_eq!(command.action, expected_action);
                    assert_eq!(
                        command.enabled,
                        menu.target == FileTarget::Layout
                            || operation != FileOperation::Edit
                            || phase == TimerPhase::NotRunning
                    );
                }
            }
        }
    }
}

fn assert_icon(actual: &IconDefinition, expected: &IconDefinition) {
    // Catalog entries are const values, so pointer identity need not survive
    // promotion across modules. Compare their actual immutable drawing geometry.
    assert_eq!(
        format!("{:?}", actual.view_box),
        format!("{:?}", expected.view_box)
    );
    assert_eq!(
        format!("{:?}", actual.elements),
        format!("{:?}", expected.elements)
    );
}

fn assert_file_menu(
    actual: &PopupMenuEntry,
    lang: Lang,
    title: Label,
    ids: [usize; 5],
    dirty: bool,
    edit_enabled: bool,
    expected_icon: &IconDefinition,
) {
    let PopupMenuEntry::Submenu {
        label,
        entries,
        enabled: true,
        active: false,
        dirty: actual_dirty,
        icon: Some(icon),
        tooltip: None,
    } = actual
    else {
        panic!("file submenus retain their chrome and state")
    };

    assert_eq!(label, resolve(title, lang));
    assert_eq!(*actual_dirty, dirty);
    assert_icon(icon, expected_icon);
    let [edit, PopupMenuEntry::Separator, new, open, save, save_as] = entries.as_slice() else {
        panic!("Edit is separated from the four file operations")
    };

    for (index, (actual, (id, label, expected_icon))) in [edit, new, open, save, save_as]
        .into_iter()
        .zip([
            (ids[0], Label::Edit, &SQUARE_PEN_ICON),
            (ids[1], Label::New, &PLUS_ICON),
            (ids[2], Label::Open, &FOLDER_OPEN_ICON),
            (ids[3], Label::Save, &SAVE_ICON),
            (ids[4], Label::SaveAs, &SAVE_ICON),
        ])
        .enumerate()
    {
        let PopupMenuEntry::Action {
            id: actual_id,
            label: actual_label,
            enabled,
            active: false,
            dirty: false,
            icon: Some(icon),
            tooltip,
        } = actual
        else {
            panic!("file actions retain their labels and chrome")
        };

        assert_eq!(*actual_id, id);
        assert_eq!(actual_label, resolve(label, lang));
        assert_eq!(*enabled, index != 0 || edit_enabled);
        assert_eq!(
            *tooltip,
            (!*enabled).then(|| resolve(Label::EditWhileRunningError, lang))
        );
        assert_icon(icon, expected_icon);
    }
}

#[test]
fn rendered_sections_preserve_order_icons_tooltips_and_empty_comparisons_in_every_language() {
    for &lang in SUPPORTED_LANGUAGES {
        for phase in [
            TimerPhase::NotRunning,
            TimerPhase::Running,
            TimerPhase::Paused,
            TimerPhase::Ended,
        ] {
            let state = snapshot(phase, Some(0), 2);
            let (entries, actions) = build_main_window_menu_entries(
                &state,
                MainWindowDialogState {
                    current_attempt_has_new_best_times: false,
                    splits_modified: false,
                    layout_modified: true,
                },
                lang,
            );
            let [
                timer,
                PopupMenuEntry::Separator,
                PopupMenuEntry::Header {
                    label: comparison_header,
                },
                PopupMenuEntry::Submenu {
                    label: comparison,
                    entries: comparisons,
                    enabled: true,
                    active: false,
                    dirty: false,
                    icon: Some(search_icon),
                    tooltip: None,
                },
                PopupMenuEntry::Toggle {
                    left_id,
                    right_id,
                    left_label,
                    right_label,
                    selected_right: false,
                },
                PopupMenuEntry::Separator,
                splits,
                layout,
                PopupMenuEntry::Separator,
                settings,
                about,
                PopupMenuEntry::Separator,
                exit,
            ] = entries.as_slice()
            else {
                panic!("the five visible sections and their dividers retain their order")
            };

            assert_eq!(comparison_header, resolve(Label::CompareAgainst, lang));
            assert_eq!(comparison, &state.current_comparison);
            assert!(comparisons.is_empty());
            assert_icon(search_icon, &SEARCH_ICON);
            assert_eq!(
                actions.get(*left_id),
                Some(&Command::SetTimingMethod(TimingMethod::RealTime))
            );
            assert_eq!(
                actions.get(*right_id),
                Some(&Command::SetTimingMethod(TimingMethod::GameTime))
            );
            assert_eq!(left_label, resolve(Label::RealTime, lang));
            assert_eq!(right_label, resolve(Label::GameTime, lang));
            assert_file_menu(
                splits,
                lang,
                Label::Splits,
                [
                    Command::EditSplits,
                    Command::NewSplits,
                    Command::OpenSplits,
                    Command::SaveSplits,
                    Command::SaveSplitsAs,
                ]
                .map(|action| id(&actions, action)),
                false,
                phase == TimerPhase::NotRunning,
                &LIST_ICON,
            );
            assert_file_menu(
                layout,
                lang,
                Label::Layout,
                [
                    Command::EditLayout,
                    Command::NewLayout,
                    Command::OpenLayout,
                    Command::SaveLayout,
                    Command::SaveLayoutAs,
                ]
                .map(|action| id(&actions, action)),
                true,
                true,
                &LAYERS_ICON,
            );

            for (actual, id, label, expected_icon) in [
                (settings, Command::Settings, Label::Settings, &SETTINGS_ICON),
                (about, Command::About, Label::About, &INFO_ICON),
                (exit, Command::Exit, Label::Exit, &LOG_OUT_ICON),
            ] {
                let PopupMenuEntry::Action {
                    id: actual_id,
                    label: actual_label,
                    enabled: true,
                    active: false,
                    dirty: false,
                    icon: Some(icon),
                    tooltip: None,
                } = actual
                else {
                    panic!("application actions retain their chrome")
                };

                assert_eq!(actions.get(*actual_id), Some(&id));
                assert_eq!(actual_label, resolve(label, lang));
                assert_icon(icon, expected_icon);
            }

            if phase == TimerPhase::NotRunning {
                let PopupMenuEntry::Action {
                    id,
                    label,
                    enabled: true,
                    active: false,
                    dirty: false,
                    icon: Some(icon),
                    tooltip: None,
                } = timer
                else {
                    panic!("an inactive timer retains the Start action")
                };

                assert_eq!(actions.get(*id), Some(&Command::StartTimer));
                assert_eq!(label, resolve(Label::StartTimer, lang));
                assert_icon(icon, &FILLED_PLAY_ICON);
            } else {
                let PopupMenuEntry::ButtonGrid {
                    columns: 3,
                    buttons,
                } = timer
                else {
                    panic!("the six controls keep two rows of three")
                };

                let pause = if phase == TimerPhase::Paused {
                    (Label::Resume, &FILLED_PLAY_ICON)
                } else {
                    (Label::Pause, &FILLED_PAUSE_ICON)
                };

                assert_eq!(buttons.len(), 6);

                for (index, (button, (id, label, icon))) in buttons
                    .iter()
                    .zip([
                        (Command::Split, Label::Split, &SPLIT_ICON),
                        (Command::UndoSplit, Label::UndoSplit, &ARROW_UP_ICON),
                        (Command::TogglePause, pause.0, pause.1),
                        (Command::Reset, Label::Reset, &FILLED_SQUARE_ICON),
                        (Command::SkipSplit, Label::SkipSplit, &ARROW_DOWN_ICON),
                        (
                            Command::UndoAllPauses,
                            Label::UndoAllPauses,
                            &UNDO_ALL_PAUSES_ICON,
                        ),
                    ])
                    .enumerate()
                {
                    assert_eq!(actions.get(button.id), Some(&id));
                    assert_eq!(button.label, resolve(label, lang));
                    assert_eq!(button.tooltip, Some(resolve(label, lang)));
                    assert_eq!(button.icon_stroke_width, (index == 5).then_some(2.5));
                    assert_icon(button.icon, icon);
                }
            }
        }
    }
}
