//! Group identity, localization, cache reuse and current-state admission without
//! native windows, registered hotkeys or saved preference access.

use crate::{
    app::{LiveSplitOne, menu::presentation::build, tests::support::bootstrap},
    integrations::auto_splitter_catalog::PreparationGate,
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    storage::config::Config,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        menu::model::{Command, tests::snapshot},
        windows::ABOUT_WINDOW_KEY,
    },
};
use livesplit_core::{Lang, TimerPhase, TimingMethod, hotkey};
use livesplit_gui::{
    Application, PopupCommandQueue,
    menu_bar::{Command as Selection, Definition, Group, Item, SystemAction},
    text_input::editing::Action,
};
use std::path::PathBuf;

#[track_caller]
fn application() -> LiveSplitOne {
    let mut app = LiveSplitOne::new(
        bootstrap(Lang::English, None),
        PreparationGate::new(),
        PopupCommandQueue::new().producer(),
        |_, _| Err(hotkey::Error::AlreadyRegistered),
    );

    let warning = *app.dialogs.keys().next().unwrap();
    app.close_window(warning);
    app
}

fn items(menu: &Group) -> Vec<&Item> {
    menu.items
        .iter()
        .flat_map(|item| match item {
            Item::Submenu(menu) => items(menu),
            _ => vec![item],
        })
        .collect()
}

#[track_caller]
fn selection(app: &mut LiveSplitOne, wanted: Command) -> Selection {
    app.menu_bar().unwrap();
    let cached = app.menu_bar.current.as_ref().unwrap();
    cached
        .bar
        .menus
        .iter()
        .flat_map(items)
        .find_map(|item| match item {
            Item::Command { command, .. } if cached.commands[command.index] == wanted => {
                Some(*command)
            }
            _ => None,
        })
        .expect("the fixture selects an item present in the published menu")
}

#[test]
fn all_languages_and_timer_phases_keep_command_slots_and_authored_names() {
    let mut expected = None;

    for &lang in SUPPORTED_LANGUAGES {
        for phase in [
            TimerPhase::NotRunning,
            TimerPhase::Running,
            TimerPhase::Paused,
            TimerPhase::Ended,
        ] {
            let mut state = snapshot(phase, Some(0), 2);
            state.comparisons = vec!["authored.β".into(), "author's second name".into()];
            let (bar, commands) = build(&state, lang, true, 1, 2);

            if let Some(expected) = &expected {
                assert_eq!(&commands, expected);
            } else {
                expected = Some(commands.clone());
            }

            assert!(
                !commands.contains(&Command::Exit),
                "native Quit must use deferred termination"
            );

            let entries: Vec<_> = bar.menus.iter().flat_map(items).collect();

            assert_eq!(
                entries
                    .iter()
                    .filter(|entry| matches!(
                        entry,
                        Item::System {
                            action: SystemAction::Quit,
                            ..
                        }
                    ))
                    .count(),
                1
            );

            let mut seen = vec![false; commands.len()];

            for entry in entries {
                match entry {
                    Item::Command {
                        title,
                        command,
                        selected,
                        ..
                    } => {
                        assert!(!title.is_empty());
                        assert!(!title.contains("{app}"));
                        assert_eq!(command.generation, 2);
                        assert!(!seen[command.index]);
                        seen[command.index] = true;

                        if let Command::SetComparison(index) = commands[command.index] {
                            assert_eq!(title, &state.comparisons[index]);
                            assert_eq!(*selected, index == 0);
                        }
                    }
                    Item::System { title, .. } | Item::Services(title) => {
                        assert!(!title.is_empty());
                        assert!(!title.contains("{app}"));
                    }
                    _ => {}
                }
            }

            // The two hidden alternatives retain their own command slots, so
            // the rest of the menu keeps its identities across phase changes.
            let hidden = [
                if phase == TimerPhase::NotRunning {
                    Command::Split
                } else {
                    Command::StartTimer
                },
                if phase == TimerPhase::Paused {
                    Command::Pause
                } else {
                    Command::Resume
                },
            ];
            for (command, seen) in commands.iter().zip(seen) {
                assert_eq!(seen, !hidden.contains(command));
            }
        }
    }
}

#[test]
fn close_window_is_localized_and_available_independently_of_timer_commands() {
    for &lang in SUPPORTED_LANGUAGES {
        for permitted in [false, true] {
            let (bar, _) = build(
                &snapshot(TimerPhase::Running, Some(0), 2),
                lang,
                permitted,
                1,
                2,
            );

            let file = bar
                .menus
                .iter()
                .find(|menu| menu.title == resolve(Label::MenuFile, lang))
                .unwrap();
            let Some(Item::System { title, action }) = file.items.last() else {
                panic!("Close Window must follow the file operations");
            };
            assert_eq!(title, resolve(Label::MenuCloseWindow, lang));
            assert!(!title.is_empty());
            assert!(matches!(action, SystemAction::Close));
            assert!(matches!(file.items[file.items.len() - 2], Item::Separator));

            assert_eq!(
                bar.menus
                    .iter()
                    .flat_map(items)
                    .filter(|entry| matches!(
                        entry,
                        Item::System {
                            action: SystemAction::Close,
                            ..
                        }
                    ))
                    .count(),
                1,
            );
        }
    }
}

#[test]
fn edit_actions_are_localized_and_independent_of_timer_command_availability() {
    for &lang in SUPPORTED_LANGUAGES {
        let (bar, _) = build(
            &snapshot(TimerPhase::Running, Some(0), 2),
            lang,
            false,
            1,
            2,
        );

        let menu = bar
            .menus
            .iter()
            .find(|menu| menu.title == resolve(Label::MenuEdit, lang))
            .unwrap();
        let actions: Vec<_> = menu
            .items
            .iter()
            .filter_map(|item| {
                let Item::Edit { title, action } = item else {
                    return None;
                };

                let label = match action {
                    Action::Undo => Label::Undo,
                    Action::Redo => Label::Redo,
                    Action::Cut => Label::Cut,
                    Action::Copy => Label::Copy,
                    Action::Paste => Label::Paste,
                    Action::Delete => Label::Delete,
                    Action::SelectAll => Label::SelectAll,
                };

                assert_eq!(title, resolve(label, lang));
                assert!(!title.is_empty());
                Some(*action)
            })
            .collect();
        assert_eq!(actions, Action::ALL);
    }
}

#[test]
fn unchanged_publications_keep_revision_and_owned_storage() {
    let mut app = application();
    let Definition { revision, menus } = app.menu_bar().unwrap();
    let (revision, storage) = (*revision, menus.as_ptr());

    for _ in 0..5 {
        let bar = app.menu_bar().unwrap();
        assert_eq!(bar.revision, revision);
        assert_eq!(bar.menus.as_ptr(), storage);
    }
}

#[test]
fn fixed_tokens_survive_phase_changes_and_revalidate_current_availability() {
    let mut app = application();
    let start = selection(&mut app, Command::StartTimer);
    let edit = selection(&mut app, Command::EditSplits);
    let pause = selection(&mut app, Command::Pause);
    let timer = app.main_window.as_ref().unwrap().shared_timer();
    app.on_menu_command(start);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    // A second activation of the original Start item cannot finish this
    // single-segment run. A newly published Split item has its own token.
    app.on_menu_command(start);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    app.on_menu_command(edit);
    assert!(app.splits_editor.is_none());
    app.on_menu_command(pause);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Paused);
    app.on_menu_command(pause);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Paused);
    let resume = selection(&mut app, Command::Resume);
    assert_ne!(pause, resume);
    app.on_menu_command(resume);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    app.on_menu_command(resume);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    assert_eq!(selection(&mut app, Command::EditSplits), edit);
    let split = selection(&mut app, Command::Split);
    assert_ne!(start, split);
    app.on_menu_command(split);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
}

#[test]
fn auxiliary_content_disables_timer_menu_commands_without_changing_their_identity() {
    let mut app = application();
    let start = selection(&mut app, Command::StartTimer);
    let timer = app.main_window.as_ref().unwrap().shared_timer();
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::About));
    app.on_menu_command(start);

    assert_eq!(
        timer.read().unwrap().current_phase(),
        TimerPhase::NotRunning
    );

    app.refresh_native_menu();
    let cached = app.menu_bar.current.as_ref().unwrap();

    for item in cached.bar.menus.iter().flat_map(items) {
        if let Item::Command {
            enabled, command, ..
        } = item
        {
            assert_eq!(
                *enabled,
                matches!(
                    cached.commands[command.index],
                    Command::About | Command::Settings
                )
            );
        }
    }

    app.close_window(ABOUT_WINDOW_KEY);
    app.on_menu_command(start);
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
}

#[test]
fn language_refresh_keeps_valid_commands_and_malformed_tokens_are_inert() {
    let mut app = application();
    let start = selection(&mut app, Command::StartTimer);
    let revision = app.menu_bar().unwrap().revision;
    app.ui_state.selected_language = Some(Lang::Japanese);
    app.ui_state.language.set(Lang::Japanese);
    assert_ne!(app.menu_bar().unwrap().revision, revision);
    assert_eq!(selection(&mut app, Command::StartTimer), start);
    app.on_menu_command(Selection {
        generation: start.generation,
        index: usize::MAX,
    });
    app.on_menu_command(Selection {
        generation: start.generation + 1,
        index: start.index,
    });
    let timer = app.main_window.as_ref().unwrap().shared_timer();

    assert_eq!(
        timer.read().unwrap().current_phase(),
        TimerPhase::NotRunning
    );
}

#[test]
fn timing_selection_uses_the_existing_queued_application_route() {
    let mut app = application();
    let game_time = selection(&mut app, Command::SetTimingMethod(TimingMethod::GameTime));
    app.on_menu_command(game_time);
    app.take_global_redraw_request();

    assert_eq!(
        app.main_window
            .as_ref()
            .unwrap()
            .shared_timer()
            .read()
            .unwrap()
            .current_timing_method(),
        TimingMethod::GameTime
    );
}

#[test]
fn changed_comparison_order_cannot_retarget_an_old_native_item() {
    let mut app = application();
    let old = selection(&mut app, Command::SetComparison(1));
    let timer = app.main_window.as_ref().unwrap().shared_timer();
    let mut run = timer.read().unwrap().run().clone();
    run.add_custom_comparison("authored.new").unwrap();
    timer.write().unwrap().set_run(run).unwrap();
    let before = timer.read().unwrap().current_comparison().to_owned();

    app.on_menu_command(old);
    app.take_global_redraw_request();
    assert_eq!(timer.read().unwrap().current_comparison(), before);
    let fresh = selection(&mut app, Command::SetComparison(1));
    assert_ne!(fresh.generation, old.generation);
    app.on_menu_command(fresh);
    app.take_global_redraw_request();
    assert_eq!(timer.read().unwrap().current_comparison(), "authored.new");
}

#[test]
fn known_splits_open_from_a_submenu_that_keeps_open_s_shortcut() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.known_splits = crate::ui::menu::model::tests::known(&[
        ("Celeste", "Any%", "/runs/celeste.lss"),
        ("Hollow Knight", "112%", "/runs/hk-112.lss"),
        ("Hollow Knight", "Any%", "/runs/hk-any.lss"),
    ]);
    let (bar, commands) = build(&state, Lang::English, true, 1, 1);

    let file = &bar.menus[1];
    let Item::Submenu(splits) = &file.items[0] else {
        panic!("File starts with the Splits submenu");
    };
    let open = splits
        .items
        .iter()
        .find_map(|item| match item {
            Item::Submenu(open) if open.title == resolve(Label::OpenSubmenu, Lang::English) => {
                Some(open)
            }
            _ => None,
        })
        .expect("known splits turn Open into a submenu");

    let title = |item: &Item| match item {
        Item::Command {
            title,
            command,
            shortcut,
            ..
        } => (
            title.clone(),
            commands[command.index],
            shortcut.map(|shortcut| shortcut.key),
        ),
        _ => panic!("expected a command"),
    };

    let [
        celeste,
        Item::Submenu(hollow_knight),
        Item::Separator,
        from_file,
    ] = &open.items[..]
    else {
        panic!("the Open submenu lists the games, then From File");
    };
    assert_eq!(
        title(celeste),
        (
            "Celeste - Any%".to_owned(),
            Command::OpenKnownSplits(0),
            None
        )
    );
    assert_eq!(hollow_knight.title, "Hollow Knight");
    assert_eq!(
        hollow_knight.items.iter().map(title).collect::<Vec<_>>(),
        [
            ("112%".to_owned(), Command::OpenKnownSplits(1), None),
            ("Any%".to_owned(), Command::OpenKnownSplits(2), None),
        ]
    );
    assert_eq!(
        title(from_file),
        (
            resolve(Label::FromFile, Lang::English).to_owned(),
            Command::OpenSplits,
            Some('o')
        )
    );
}

#[test]
fn a_changed_list_of_known_splits_cannot_retarget_an_old_native_item() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.lss");
    let second = directory.path().join("second.lss");
    crate::app::workflows::documents::tests::write_run(&first, "fixture.first");
    crate::app::workflows::documents::tests::write_run(&second, "fixture.second");
    let mut app = crate::app::workflows::documents::tests::application(Lang::English);
    app.on_open_files(vec![first.clone()]);
    app.on_lifecycle_work();

    let old = selection(&mut app, Command::OpenKnownSplits(0));
    app.on_open_files(vec![second.clone()]);
    app.on_lifecycle_work();
    // "first" is still the first known file, but the list grew, and the
    // native items after it moved; the old token must be inert.
    app.on_menu_command(old);
    app.on_lifecycle_work();
    assert_eq!(
        crate::app::workflows::documents::tests::game(&app),
        "fixture.second"
    );

    let fresh = selection(&mut app, Command::OpenKnownSplits(0));
    assert_ne!(fresh.generation, old.generation);
    app.on_menu_command(fresh);
    app.on_lifecycle_work();
    assert_eq!(
        crate::app::workflows::documents::tests::game(&app),
        "fixture.first"
    );
}

#[test]
fn known_layouts_open_from_the_layout_menu_s_open_submenu() {
    let mut state = snapshot(TimerPhase::NotRunning, None, 1);
    state.known_layouts = vec![PathBuf::from("/layouts/compact.ls1l")];
    let (bar, commands) = build(&state, Lang::English, true, 1, 1);

    let file = &bar.menus[1];
    let Item::Submenu(layout) = &file.items[1] else {
        panic!("File's Layout submenu follows Splits");
    };
    assert_eq!(layout.title, resolve(Label::Layout, Lang::English));
    let open = layout
        .items
        .iter()
        .find_map(|item| match item {
            Item::Submenu(open) if open.title == resolve(Label::OpenSubmenu, Lang::English) => {
                Some(open)
            }
            _ => None,
        })
        .expect("known layouts turn Open into a submenu");

    let [
        Item::Command { title, command, .. },
        Item::Separator,
        Item::Command {
            title: from_file,
            command: from_file_command,
            shortcut: None,
            ..
        },
    ] = &open.items[..]
    else {
        panic!("the Open submenu lists the layouts, then From File");
    };
    assert_eq!(
        (title.as_str(), commands[command.index]),
        ("compact", Command::OpenKnownLayout(0))
    );
    assert_eq!(
        (from_file.as_str(), commands[from_file_command.index]),
        (resolve(Label::FromFile, Lang::English), Command::OpenLayout)
    );
}

#[test]
fn a_changed_list_of_known_layouts_cannot_retarget_an_old_native_item() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.ls1l");
    let second = directory.path().join("second.ls1l");
    crate::app::workflows::documents::tests::write_layout(&first);
    crate::app::workflows::documents::tests::write_layout(&second);
    let mut app = crate::app::workflows::documents::tests::application(Lang::English);
    app.on_open_files(vec![second.clone()]);
    app.on_lifecycle_work();

    let old = selection(&mut app, Command::OpenKnownLayout(0));
    app.on_open_files(vec![first.clone()]);
    app.on_lifecycle_work();
    // "first" now comes first, so index 0 names another file than when the
    // old token was made; the old token must be inert.
    app.on_menu_command(old);
    app.on_lifecycle_work();
    assert_eq!(
        app.config.read(Config::current_layout_path),
        Some(first.clone())
    );

    let fresh = selection(&mut app, Command::OpenKnownLayout(1));
    assert_ne!(fresh.generation, old.generation);
    app.on_menu_command(fresh);
    app.on_lifecycle_work();
    assert_eq!(app.config.read(Config::current_layout_path), Some(second));
}
