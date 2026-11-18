//! Application menu policy without widgets, native menus or command effects.
//! Fixtures provide immutable run snapshots; tests never initialize hotkeys.

use crate::{application_menu::*, localization::SUPPORTED_LANGUAGES};
use std::path::PathBuf;

/// Immutable fixture shared with the popup adapter's windowless rendering tests.
pub fn snapshot(phase: TimerPhase, index: Option<usize>, segment_count: usize) -> State {
    State {
        current_phase: phase,
        auto_splitter_active: false,
        editing_splits: false,
        editing_auto_splitter: false,
        current_split_index: index,
        segment_count,
        current_comparison: "authored.β".to_owned(),
        comparisons: Vec::new(),
        current_timing_method: TimingMethod::RealTime,
        splits_modified: false,
        layout_modified: false,
        known_splits: Vec::new(),
        current_splits_path: None,
        known_layouts: Vec::new(),
        current_layout_path: None,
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

/// Known splits in the configuration's order (game, category, path), as the
/// popup and native renderers' tests also use them.
pub fn known(entries: &[(&str, &str, &str)]) -> Vec<KnownSplits> {
    entries
        .iter()
        .map(|&(game, category, path)| KnownSplits {
            game: game.to_owned(),
            category: category.to_owned(),
            path: PathBuf::from(path),
        })
        .collect()
}

/// A known file as the tests compare it: its label, the index it opens and
/// whether it is the open file.
type FileRow = (String, usize, bool);

/// A known splits file as the tests compare it.
#[track_caller]
fn known_splits_row(file: &KnownFile) -> FileRow {
    let Command::OpenKnownSplits(index) = file.command else {
        panic!("known files open known splits: {:?}", file.command);
    };
    (file.label.clone(), index, file.selected)
}

/// A flattened view of `known_games`: each row's title and, for a game with
/// several files, its categories. Loops rather than iterator adapters keep
/// the caller's location for a failure, which closures cannot track.
#[track_caller]
fn rows(state: &State) -> Vec<(String, Vec<FileRow>)> {
    let mut rows = Vec::new();

    for game in state.known_games() {
        let mut files = Vec::new();

        match &game {
            KnownRow::File(single) => files.push(known_splits_row(single)),
            KnownRow::Categories {
                files: categories, ..
            } => {
                for file in categories {
                    files.push(known_splits_row(file));
                }
            }
        }

        rows.push((game.title().to_owned(), files));
    }

    rows
}

#[test]
fn known_splits_list_one_row_per_game_ordered_ignoring_case() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.known_splits = known(&[
        ("", "", "/runs/loose.lss"),
        ("", "Glitchless", "/runs/nameless.lss"),
        ("Hollow Knight", "Any%", "/runs/hk-any.lss"),
        ("Hollow Knight", "112%", "/runs/hk-112.lss"),
        ("Ori", "", "/runs/ori.lss"),
        ("Super Mario 64", "120 Star", "/runs/y.lss"),
        ("Super Mario 64", "120 Star", "/runs/x.lss"),
        ("celeste", "Any%", "/runs/celeste.lss"),
    ]);
    state.current_splits_path = Some(PathBuf::from("/runs/hk-112.lss"));

    assert_eq!(
        rows(&state),
        [
            // A game with one file is that file's row, also in lowercase.
            (
                "celeste - Any%".to_owned(),
                vec![("celeste - Any%".to_owned(), 7, false)]
            ),
            // Without a game, the category or else the file name titles it.
            (
                "Glitchless".to_owned(),
                vec![("Glitchless".to_owned(), 1, false)]
            ),
            (
                "Hollow Knight".to_owned(),
                vec![("112%".to_owned(), 3, true), ("Any%".to_owned(), 2, false),],
            ),
            (
                "loose.lss".to_owned(),
                vec![("loose.lss".to_owned(), 0, false)]
            ),
            ("Ori".to_owned(), vec![("Ori".to_owned(), 4, false)]),
            // One category from two files names the files.
            (
                "Super Mario 64".to_owned(),
                vec![
                    ("[1] x.lss (120 Star)".to_owned(), 6, false),
                    ("[2] y.lss (120 Star)".to_owned(), 5, false),
                ],
            ),
        ]
    );

    // A game's single row is a file, not a submenu of one category.
    assert!(matches!(state.known_games()[0], KnownRow::File(_)));
    assert!(matches!(
        state.known_games()[2],
        KnownRow::Categories { .. }
    ));
}

#[test]
fn known_splits_that_would_read_the_same_are_told_apart_by_their_files() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.known_splits = known(&[
        ("", "Any%", "/runs/a/nameless.lss"),
        ("", "Any%", "/runs/b/nameless.lss"),
        ("", "", "/runs/a/loose.lss"),
        ("", "", "/runs/b/loose.lss"),
        ("Game", "Any%", "/runs/a/splits.lss"),
        ("Game", "Any%", "/runs/b/splits.lss"),
        ("Game", "Any%", "/runs/c/other.lss"),
    ]);
    let mut seen = HashSet::new();
    for (title, files) in rows(&state) {
        assert!(seen.insert(title));
        let mut labels = HashSet::new();
        for (label, index, _) in files {
            assert!(labels.insert(label.clone()));
            assert!(label.starts_with('['));
            assert!(label.contains(&file_name(&state.known_splits[index].path)));
        }
    }
}

#[test]
fn known_splits_turn_open_into_a_submenu_ending_with_from_file() {
    for &lang in SUPPORTED_LANGUAGES {
        let mut state = snapshot(TimerPhase::Running, Some(0), 1);
        assert!(state.known_games().is_empty());
        assert_eq!(
            state.describe(Command::OpenSplits, lang).unwrap().label,
            resolve(Label::Open, lang)
        );
        assert!(state.describe(Command::OpenKnownSplits(0), lang).is_none());

        state.known_splits = known(&[("Game", "Category", "/runs/game.lss")]);
        assert_eq!(
            state.describe(Command::OpenSplits, lang).unwrap().label,
            resolve(Label::FromFile, lang)
        );
        // Known splits leave the layouts' Open as it was.
        assert_eq!(
            state.describe(Command::OpenLayout, lang).unwrap().label,
            resolve(Label::Open, lang)
        );
        assert!(state.known_rows(FileTarget::Layout).is_empty());
        assert_eq!(
            State::open_submenu_title(lang),
            resolve(Label::OpenSubmenu, lang)
        );

        // Opening a known file is available in every timer phase, as Open is;
        // the workflow asks about the attempt in progress.
        let open = state.describe(Command::OpenKnownSplits(0), lang).unwrap();
        assert!(open.enabled);
        assert_eq!(open.label, "game.lss");
        assert!(state.describe(Command::OpenKnownSplits(1), lang).is_none());
    }
}

/// The layouts' Open submenu rows as (label, index, selected).
#[track_caller]
fn layout_rows(state: &State) -> Vec<FileRow> {
    let mut rows = Vec::new();

    for row in state.known_rows(FileTarget::Layout) {
        let KnownRow::File(file) = row else {
            panic!("layouts have no categories, so every row is a file");
        };
        let Command::OpenKnownLayout(index) = file.command else {
            panic!("known layout rows open known layouts: {:?}", file.command);
        };
        rows.push((file.label, index, file.selected));
    }

    rows
}

#[test]
fn known_layouts_list_one_row_per_file_by_name_ignoring_case() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    // The configuration's order: by path.
    state.known_layouts = [
        "/layouts/a/Shared.ls1l",
        "/layouts/b/Shared.lsl",
        "/layouts/big.lsl",
        "/layouts/Compact.ls1l",
    ]
    .map(PathBuf::from)
    .to_vec();
    state.current_layout_path = Some(PathBuf::from("/layouts/Compact.ls1l"));

    let mut expected = vec![
        // The file name without its extension titles a layout.
        ("big".to_owned(), 2, false),
        ("Compact".to_owned(), 3, true),
        // A name several layouts share gives way to their paths.
        ("[1] Shared.ls1l (Shared)".to_owned(), 0, false),
        ("[2] Shared.lsl (Shared)".to_owned(), 1, false),
    ];
    expected.sort_by(|left, right| caseless(&left.0, &right.0));
    assert_eq!(layout_rows(&state), expected);
}

#[test]
fn known_layouts_turn_open_into_a_submenu_ending_with_from_file() {
    for &lang in SUPPORTED_LANGUAGES {
        let mut state = snapshot(TimerPhase::Running, Some(0), 1);
        assert!(state.describe(Command::OpenKnownLayout(0), lang).is_none());

        state.known_layouts = vec![PathBuf::from("/layouts/compact.ls1l")];
        assert_eq!(
            state.describe(Command::OpenLayout, lang).unwrap().label,
            resolve(Label::FromFile, lang)
        );
        // Known layouts leave the splits' Open as it was.
        assert_eq!(
            state.describe(Command::OpenSplits, lang).unwrap().label,
            resolve(Label::Open, lang)
        );
        assert!(state.known_rows(FileTarget::Splits).is_empty());

        // Opening a known layout is available in every timer phase, as Open
        // is; the workflow asks about unsaved changes.
        let open = state.describe(Command::OpenKnownLayout(0), lang).unwrap();
        assert!(open.enabled && !open.selected);
        assert_eq!(open.label, "compact.ls1l");
        state.current_layout_path = state.known_layouts.first().cloned();
        assert!(
            state
                .describe(Command::OpenKnownLayout(0), lang)
                .unwrap()
                .selected
        );
        assert!(state.describe(Command::OpenKnownLayout(1), lang).is_none());
    }
}

#[test]
fn generated_file_labels_cannot_collide_with_authored_labels_or_submenu_titles() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.known_splits = known(&[
        ("", "X", "/r/a.lss"),
        ("", "X", "/r/b.lss"),
        ("", "X (a.lss)", "/r/c.lss"),
        ("Game", "A", "/r/d.lss"),
        ("Game", "B", "/r/e.lss"),
        ("", "Game", "/r/f.lss"),
        ("", "[1] a.lss (X)", "/r/g.lss"),
    ]);
    let rows = state.known_games();
    let labels: HashSet<_> = rows.iter().map(KnownRow::title).collect();
    assert_eq!(labels.len(), rows.len());
    // The distinguishing ordinal precedes long paths, so end ellipsis cannot
    // erase it even when the differing directory is very late in the path.
    let prefix = "/long/common/prefix".repeat(40);
    let mut entries = vec![(0, "X".to_owned()), (1, "X".to_owned())];
    let paths = [
        PathBuf::from(format!("{prefix}/a/file.lss")),
        PathBuf::from(format!("{prefix}/b/file.lss")),
    ];
    distinguish(&mut entries, |index| &paths[index], &[]);
    assert!(entries[0].1.starts_with("[1] "));
    assert!(entries[1].1.starts_with("[2] "));
    assert!(
        entries[0]
            .1
            .contains(&display_path(&PathBuf::from("a").join("file.lss")))
    );
    assert!(
        entries[1]
            .1
            .contains(&display_path(&PathBuf::from("b").join("file.lss")))
    );
    assert!(!entries[0].1.contains(&prefix));
}

#[test]
fn large_histories_keep_every_collision_distinct() {
    for count in [1_000, 10_000] {
        let paths: Vec<_> = (0..count)
            .map(|index| PathBuf::from(format!("/runs/{index}/same.lss")))
            .collect();
        let mut entries: Vec<_> = (0..count).map(|index| (index, "same".to_owned())).collect();
        let started = std::time::Instant::now();
        distinguish(&mut entries, |index| &paths[index], &[]);
        assert_eq!(
            entries
                .iter()
                .map(|(_, label)| label)
                .collect::<HashSet<_>>()
                .len(),
            count
        );
        eprintln!("disambiguate {count} history rows: {:?}", started.elapsed());
    }
}

#[cfg(unix)]
#[test]
fn undecodable_file_names_keep_distinct_escaped_units() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let a = PathBuf::from(OsString::from_vec(b"/runs/a\x80.lss".to_vec()));
    let b = PathBuf::from(OsString::from_vec(b"/runs/a\x81.lss".to_vec()));
    assert_ne!(display_path(&a), display_path(&b));
    assert!(display_path(&a).contains("\\x80"));
    assert!(display_path(&b).contains("\\x81"));
}
