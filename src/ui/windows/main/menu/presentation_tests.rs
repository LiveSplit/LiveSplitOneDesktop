//! Pure menu construction with saved-language policy and supplied run state.
//! Native popup creation, hotkeys, timer commands and persistence stay outside.

use crate::{
    localization::{self, AutomaticLanguage, Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    storage::config::{Config, appearance::ThemePreference},
    ui::{
        menu::model::{tests::snapshot, *},
        windows::main::{MainWindow, menu::presentation::build_main_window_menu_entries},
    },
};
use livesplit_core::{Lang, TimingMethod, timing::TimerPhase};
use livesplit_gui::{
    icons::{
        ARROW_DOWN_ICON, ARROW_UP_ICON, FILLED_PAUSE_ICON, FILLED_PLAY_ICON, FILLED_SQUARE_ICON,
        FOLDER_OPEN_ICON, INFO_ICON, LAYERS_ICON, LIST_ICON, LOG_OUT_ICON, PLUS_ICON, SAVE_ICON,
        SEARCH_ICON, SETTINGS_ICON, SPLIT_ICON, SQUARE_PEN_ICON, UNDO_ALL_PAUSES_ICON,
    },
    widgets::{IconDefinition, MenuToggleSide, PopupMenuActionMap, PopupMenuEntry},
};
use std::{collections::BTreeSet, iter, path::PathBuf};

#[track_caller]
pub fn id(actions: &PopupMenuActionMap<Command>, target: Command) -> usize {
    let mut id = 0;

    while let Some(action) = actions.get(id) {
        if *action == target {
            return id;
        }

        id += 1;
    }

    panic!("the menu contains the expected typed action: {target:?}");
}

#[track_caller]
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

        let config = Config::with_ui_preferences(selected, ThemePreference::Automatic);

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
                auto_splitter_active: false,
                editing_splits: false,
                editing_auto_splitter: false,
                current_split_index: index,
                segment_count: 2,
                current_comparison: comparisons[1].clone(),
                comparisons: comparisons.to_vec(),
                current_timing_method: TimingMethod::GameTime,
                splits_modified: true,
                layout_modified: false,
                known_splits: Vec::new(),
                current_splits_path: None,
                known_layouts: Vec::new(),
                current_layout_path: None,
            };

            let (entries, actions) = build_main_window_menu_entries(
                &state,
                MainWindow::configured_language(&config, &automatic),
            );

            assert!(matches!(
                action(&entries, &actions, Command::Settings),
                PopupMenuEntry::Action { label, .. } if label == resolve(Label::Settings, saved)
            ));
            assert!(matches!(
                action(&entries, &actions, Command::EditSplits),
                PopupMenuEntry::Action { enabled, label, .. }
                    if *enabled == (phase == TimerPhase::NotRunning)
                        && label == resolve(Label::Edit, saved)
            ));

            for (index, name) in comparisons.iter().enumerate() {
                assert!(matches!(
                    action(&entries, &actions, Command::SetComparison(index)),
                    PopupMenuEntry::Action { label, active, .. }
                        if label == name && *active == (index == 1)
                ));
            }

            assert!(entries.iter().any(|entry| matches!(
                entry,
                PopupMenuEntry::Submenu { label, dirty: true, .. }
                    if label == resolve(Label::Splits, saved)
            )));
            assert!(entries.iter().any(|entry| matches!(
                entry,
                PopupMenuEntry::Submenu { label, dirty: false, .. }
                    if label == resolve(Label::Layout, saved)
            )));
            let real_time = Command::SetTimingMethod(TimingMethod::RealTime);
            let game_time = Command::SetTimingMethod(TimingMethod::GameTime);
            assert!(entries.iter().any(|entry| matches!(
                entry,
                PopupMenuEntry::Toggle {
                    left_id,
                    right_id,
                    left_label,
                    right_label,
                    selected: MenuToggleSide::Right,
                } if actions.get(*left_id) == Some(&real_time)
                    && actions.get(*right_id) == Some(&game_time)
                    && left_label == resolve(Label::RealTime, saved)
                    && right_label == resolve(Label::GameTime, saved)
            )));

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
                        if phase == TimerPhase::Paused {
                            Command::Resume
                        } else {
                            Command::Pause
                        },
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
                assert!(matches!(
                    action(&entries, &actions, Command::StartTimer),
                    PopupMenuEntry::Action { label, enabled: true, .. }
                        if label == resolve(Label::StartTimer, saved)
                ));
            }
        }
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
    let (entries, actions) = build_main_window_menu_entries(&state, Lang::Japanese);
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

#[track_caller]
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

#[track_caller]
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
    let (edit, files) = entries.split_first().unwrap();
    let files = if matches!(title, Label::Splits) {
        let (settings, files) = files.split_first().unwrap();
        assert!(
            matches!(settings, PopupMenuEntry::Action { label, enabled, .. }
            if label == resolve(Label::AutoSplitterMenu, lang) && *enabled == edit_enabled)
        );
        files
    } else {
        files
    };
    let [PopupMenuEntry::Separator, new, open, save, save_as] = files else {
        panic!("Editor commands are separated from the four file operations")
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
            tooltip.as_deref(),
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
            let mut state = snapshot(phase, Some(0), 2);
            state.layout_modified = true;
            let (entries, actions) = build_main_window_menu_entries(&state, lang);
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
                    selected: MenuToggleSide::Left,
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
                    (Command::Resume, Label::Resume, &FILLED_PLAY_ICON)
                } else {
                    (Command::Pause, Label::Pause, &FILLED_PAUSE_ICON)
                };

                assert_eq!(buttons.len(), 6);

                for (index, (button, (id, label, icon))) in buttons
                    .iter()
                    .zip([
                        (Command::Split, Label::Split, &SPLIT_ICON),
                        (Command::UndoSplit, Label::UndoSplit, &ARROW_UP_ICON),
                        pause,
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

#[test]
fn known_splits_open_from_a_submenu_of_games_and_their_categories() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    let (entries, actions) = build_main_window_menu_entries(&state, Lang::English);
    // Without known splits, Open is the action that shows the file dialog.
    assert!(matches!(
        action(&entries, &actions, Command::OpenSplits),
        PopupMenuEntry::Action { label, .. } if label == resolve(Label::Open, Lang::English)
    ));

    state.known_splits = crate::ui::menu::model::tests::known(&[
        ("Celeste", "Any%", "/runs/celeste.lss"),
        ("Hollow Knight", "112%", "/runs/hk-112.lss"),
        ("Hollow Knight", "Any%", "/runs/hk-any.lss"),
    ]);
    state.current_splits_path = Some(PathBuf::from("/runs/hk-any.lss"));
    let (entries, actions) = build_main_window_menu_entries(&state, Lang::English);

    let splits = entries
        .iter()
        .find_map(|entry| match entry {
            PopupMenuEntry::Submenu { label, entries, .. }
                if label == resolve(Label::Splits, Lang::English) =>
            {
                Some(entries)
            }
            _ => None,
        })
        .expect("the menu has a Splits submenu");

    let open = splits
        .iter()
        .find_map(|entry| match entry {
            PopupMenuEntry::Submenu { label, entries, .. }
                if label == resolve(Label::OpenSubmenu, Lang::English) =>
            {
                Some(entries)
            }
            _ => None,
        })
        .expect("known splits turn Open into a submenu");

    let [celeste, hollow_knight, PopupMenuEntry::Separator, from_file] = &open[..] else {
        panic!("the Open submenu lists the games, then From File");
    };

    assert!(matches!(
        celeste,
        PopupMenuEntry::Action { id, label, active: false, .. }
            if label == "Celeste - Any%" && actions.get(*id) == Some(&Command::OpenKnownSplits(0))
    ));

    let PopupMenuEntry::Submenu {
        label,
        entries: categories,
        ..
    } = hollow_knight
    else {
        panic!("a game with several files is a submenu");
    };
    assert_eq!(label, "Hollow Knight");
    assert!(matches!(
        &categories[..],
        [
            PopupMenuEntry::Action { id: first, label: first_label, active: false, .. },
            PopupMenuEntry::Action { id: second, label: second_label, active: true, .. },
        ] if first_label == "112%"
            && actions.get(*first) == Some(&Command::OpenKnownSplits(1))
            && second_label == "Any%"
            && actions.get(*second) == Some(&Command::OpenKnownSplits(2))
    ));

    assert!(matches!(
        from_file,
        PopupMenuEntry::Action { id, label, .. }
            if label == resolve(Label::FromFile, Lang::English)
                && actions.get(*id) == Some(&Command::OpenSplits)
    ));
}

#[test]
fn known_layouts_open_from_a_submenu_of_their_files() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.known_layouts = vec![
        PathBuf::from("/layouts/compact.ls1l"),
        PathBuf::from("/layouts/Big.lsl"),
    ];
    state.current_layout_path = Some(PathBuf::from("/layouts/Big.lsl"));
    let (entries, actions) = build_main_window_menu_entries(&state, Lang::English);

    let layout = entries
        .iter()
        .find_map(|entry| match entry {
            PopupMenuEntry::Submenu { label, entries, .. }
                if label == resolve(Label::Layout, Lang::English) =>
            {
                Some(entries)
            }
            _ => None,
        })
        .expect("the menu has a Layout submenu");

    let open = layout
        .iter()
        .find_map(|entry| match entry {
            PopupMenuEntry::Submenu { label, entries, .. }
                if label == resolve(Label::OpenSubmenu, Lang::English) =>
            {
                Some(entries)
            }
            _ => None,
        })
        .expect("known layouts turn Open into a submenu");

    assert!(matches!(
        &open[..],
        [
            PopupMenuEntry::Action { id: big, label: big_label, active: true, .. },
            PopupMenuEntry::Action { id: compact, label: compact_label, active: false, .. },
            PopupMenuEntry::Separator,
            PopupMenuEntry::Action { id: from_file, label: from_file_label, .. },
        ] if big_label == "Big"
            && actions.get(*big) == Some(&Command::OpenKnownLayout(1))
            && compact_label == "compact"
            && actions.get(*compact) == Some(&Command::OpenKnownLayout(0))
            && from_file_label == resolve(Label::FromFile, Lang::English)
            && actions.get(*from_file) == Some(&Command::OpenLayout)
    ));
}
