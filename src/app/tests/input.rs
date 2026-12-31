//! Windowless hotkey suspension and independent auto-splitter command delivery.
//!
//! Captured hotkey callbacks and real timer commands exercise ownership without
//! native hooks, windows, preference I/O or network. Backend registration intent
//! has separate platform tests. Timer questions arbitrate undecided resets.

use crate::{
    app::{LiveSplitOne, tests::support::bootstrap},
    integrations::auto_splitter_catalog::PreparationGate,
    storage::config::Config,
    timer::commands::MainWindowCommandSink,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand, MessageDialogKind},
        menu::model::{Command as MenuCommand, TimerControl},
        windows::{
            ABOUT_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY, SETTINGS_WINDOW_KEY,
            SPLITS_EDITOR_WINDOW_KEY, WindowWidget,
        },
    },
    workflows::save_before_action::MainWindowWorkflow,
};
use livesplit_core::{
    Lang, TimeSpan, Timer, TimerPhase, TimingMethod,
    event::{self, CommandSink, TimerQuery},
    hotkey,
};
use livesplit_gui::{
    Application, FullscreenMode, PopupCommandQueue, WindowKey, WindowLevel,
    input::{ElementState, Key, KeyCode, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    widgets::Event,
};
use std::{
    assert_matches,
    cell::Cell,
    future::Future,
    pin::pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

const AUXILIARY_WINDOWS: [(AuxiliaryWindow, WindowKey); 4] = [
    (AuxiliaryWindow::SplitsEditor, SPLITS_EDITOR_WINDOW_KEY),
    (AuxiliaryWindow::LayoutEditor, LAYOUT_EDITOR_WINDOW_KEY),
    (AuxiliaryWindow::Settings, SETTINGS_WINDOW_KEY),
    (AuxiliaryWindow::About, ABOUT_WINDOW_KEY),
];

#[test]
fn unavailable_global_hooks_use_saved_local_bindings_and_respect_auxiliary_windows() {
    let (mut app, _, timer) = application();

    // The saved fixture uses F9 for Start/Split so a fallback to core's
    // default keypad bindings cannot pass this test.
    let event = KeyEvent {
        physical_key: PhysicalKey::Code(KeyCode::F9),
        logical_key: Key::Named(NamedKey::F9),
        key_without_modifiers: Key::Named(NamedKey::F9),
        text: None,
        text_with_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
    };

    let locally_supported = cfg!(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux"
    ));
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::SplitsEditor));
    assert!(app.windows.contains(SPLITS_EDITOR_WINDOW_KEY));
    let main = app.windows.main_mut().unwrap();
    main.handle_event(Event::WindowFocused(true));
    assert!(!main.handle_event(Event::KeyboardInput(&event)).needs_redraw);
    assert_eq!(timer.get_timer().current_phase(), TimerPhase::NotRunning);
    assert!(app.on_window_close_requested(SPLITS_EDITOR_WINDOW_KEY));

    let main = app.windows.main_mut().unwrap();
    main.handle_event(Event::WindowFocused(true));

    assert_eq!(
        main.handle_event(Event::KeyboardInput(&event)).needs_redraw,
        locally_supported
    );

    let phase = if locally_supported {
        TimerPhase::Running
    } else {
        TimerPhase::NotRunning
    };
    assert_eq!(timer.get_timer().current_phase(), phase);

    for (state, repeat) in [
        (ElementState::Pressed, true),
        (ElementState::Released, false),
    ] {
        let ignored = KeyEvent {
            state,
            repeat,
            ..event.clone()
        };
        assert!(
            !main
                .handle_event(Event::KeyboardInput(&ignored))
                .needs_redraw
        );
        assert_eq!(timer.get_timer().current_phase(), phase);
    }

    for (window, key) in AUXILIARY_WINDOWS {
        app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
        if key == SPLITS_EDITOR_WINDOW_KEY && phase != TimerPhase::NotRunning {
            assert!(!app.windows.contains(key));
            continue;
        }
        let main = app.windows.main_mut().unwrap();
        // Even a click back into the timer must not reactivate local bindings
        // while any editor/dialog owns the interaction.
        main.handle_event(Event::WindowFocused(true));
        assert!(!main.handle_event(Event::KeyboardInput(&event)).needs_redraw);
        assert_eq!(timer.get_timer().current_phase(), phase);
        assert!(app.on_window_close_requested(key));
    }

    let main = app.windows.main_mut().unwrap();

    assert_eq!(
        main.handle_event(Event::KeyboardInput(&event)).needs_redraw,
        locally_supported
    );

    assert_eq!(
        timer.get_timer().current_phase(),
        if locally_supported {
            TimerPhase::Ended
        } else {
            TimerPhase::NotRunning
        },
    );
}

#[test]
fn application_menu_commands_keep_existing_routes_without_popup_item_ids() {
    let (mut app, _, timer) = application();

    for (command, key) in [
        (MenuCommand::EditSplits, SPLITS_EDITOR_WINDOW_KEY),
        (MenuCommand::EditLayout, LAYOUT_EDITOR_WINDOW_KEY),
        (MenuCommand::Settings, SETTINGS_WINDOW_KEY),
        (MenuCommand::About, ABOUT_WINDOW_KEY),
    ] {
        let update = app.windows.main_mut().unwrap().apply_menu_command(command);
        assert!(app.apply_update(update));
        assert!(app.windows.contains(key));
        app.close_window(key);
    }

    for (command, expected) in [
        (MenuCommand::NewSplits, MainWindowWorkflow::NewSplits),
        (MenuCommand::OpenSplits, MainWindowWorkflow::OpenSplits),
        (MenuCommand::NewLayout, MainWindowWorkflow::NewLayout),
        (MenuCommand::OpenLayout, MainWindowWorkflow::OpenLayout),
        (MenuCommand::Exit, MainWindowWorkflow::Exit),
    ] {
        let update = app.windows.main_mut().unwrap().apply_menu_command(command);
        assert!(update.needs_redraw);
        assert!(matches!(
            update.message,
            Some(MainWindowCommand::BeginWorkflow(workflow)) if workflow == expected
        ));
    }

    let main = app.windows.main_mut().unwrap();

    assert!(
        main.apply_menu_command(MenuCommand::StartTimer)
            .needs_redraw
    );

    assert_eq!(timer.get_timer().current_phase(), TimerPhase::Running);

    assert!(main.apply_menu_command(MenuCommand::Pause).needs_redraw);

    assert_eq!(timer.get_timer().current_phase(), TimerPhase::Paused);

    assert!(main.apply_menu_command(MenuCommand::Resume).needs_redraw);

    assert_eq!(timer.get_timer().current_phase(), TimerPhase::Running);

    assert!(
        main.apply_menu_command(MenuCommand::SetTimingMethod(TimingMethod::GameTime))
            .needs_redraw
    );

    // A comparison may have disappeared since a native menu cached its item.
    // Preserve the existing no-op behavior for an index outside the current run.
    let update = main.apply_menu_command(MenuCommand::SetComparison(usize::MAX));
    assert!(!update.needs_redraw);
    assert!(update.message.is_none());

    // Timing/comparison changes retain the normal queued application route.
    // Observe them after the same wake callback that drains timer requests.
    app.take_global_redraw_request();

    assert_eq!(
        timer.get_timer().current_timing_method(),
        TimingMethod::GameTime
    );
}

#[test]
fn stale_timer_menu_actions_keep_the_operation_shown_to_the_runner() {
    let (mut app, _, sink) = application();
    let main = app.windows.main_mut().unwrap();

    // Each transition happens after the menu captures its action. A module
    // can continue timing while the runner is choosing a menu item.
    assert_ok(sink.start());
    main.apply_menu_command(MenuCommand::StartTimer);
    assert_eq!(sink.get_timer().current_phase(), TimerPhase::Running);

    assert_ok(sink.pause());
    main.apply_menu_command(TimerControl::Pause.action());
    assert_eq!(sink.get_timer().current_phase(), TimerPhase::Paused);
    assert_ok(sink.resume());
    main.apply_menu_command(TimerControl::Resume.action());
    assert_eq!(sink.get_timer().current_phase(), TimerPhase::Running);

    let reset = sink.reset(Some(false));
    app.take_global_redraw_request();
    assert_ok(reset);
    let main = app.windows.main_mut().unwrap();
    for action in [
        TimerControl::Split,
        TimerControl::Pause,
        TimerControl::Resume,
    ] {
        main.apply_menu_command(action.action());
        assert_eq!(sink.get_timer().current_phase(), TimerPhase::NotRunning);
    }
}

#[track_caller]
fn application() -> (LiveSplitOne, MainWindowCommandSink, MainWindowCommandSink) {
    let bootstrap = bootstrap(Lang::English, None);
    let mut saved = serde_json::to_value(Config::default()).unwrap();
    saved["settings"]["always_on_top"] = true.into();
    saved["hotkeys"]["split"] = "F9".into();
    bootstrap
        .config
        .update(|stored| *stored = serde_json::from_value(saved).unwrap());
    let mut hotkeys = None;

    let mut app = LiveSplitOne::new(
        bootstrap,
        PreparationGate::new(),
        PopupCommandQueue::new().producer(),
        |sink, _| {
            hotkeys = Some(sink);
            Err(hotkey::Error::AlreadyRegistered)
        },
    );

    let warning = app.windows.dialog_keys().next().unwrap();
    app.close_window(warning);
    let auto_splitter = app.windows.main().unwrap().auto_splitter_command_sink();
    (app, hotkeys.unwrap(), auto_splitter)
}

#[test]
fn queued_comparisons_remember_only_names_accepted_by_the_current_run() {
    let (mut app, _, sink) = application();
    let run = sink.get_timer().run().clone();
    let selected = run.comparisons().nth(1).unwrap().to_owned();
    let writes = Rc::new(Cell::new(0));
    app.config.update(|config| {
        let writes = writes.clone();
        config.set_test_writer(move |_| writes.set(writes.get() + 1));
        config.record_splits_save("fixture.lss".into(), &sink.get_timer());
    });
    writes.set(0);

    // A menu or module can request a comparison that exists at enqueue time
    // and disappears when the splits are replaced before the next UI wake.
    const REMOVED: &str = "fixture.removed";
    let mut edited = run.clone();
    edited.add_custom_comparison(REMOVED).unwrap();
    app.windows.main_mut().unwrap().replace_run(edited).unwrap();
    let valid = sink.set_current_comparison(selected.as_str().into());
    let obsolete = sink.set_current_comparison(REMOVED.into());
    app.windows
        .main_mut()
        .unwrap()
        .replace_run(run.clone())
        .unwrap();
    app.take_global_redraw_request();

    assert_eq!(sink.get_timer().current_comparison(), selected);
    let mut reopened = Timer::new(run).unwrap();
    app.config
        .read(|config| config.configure_timer(&mut reopened));
    assert_eq!(reopened.current_comparison(), selected);
    assert_eq!(writes.get(), 1);
    assert_eq!(
        poll_result(valid),
        Poll::Ready(Ok(event::Event::ComparisonChanged))
    );
    assert_eq!(
        poll_result(obsolete),
        Poll::Ready(Err(event::Error::ComparisonDoesntExist))
    );
}

#[test]
fn queued_comparison_replies_when_delivered_or_suspended() {
    let (mut app, hotkeys, _) = application();
    let comparison = hotkeys.get_timer().current_comparison().to_owned();
    let mut request = pin!(hotkeys.set_current_comparison(comparison.as_str().into()));
    assert!(poll_result(request.as_mut()).is_pending());
    app.set_main_window_hotkeys_suspended(true);
    assert_busy(hotkeys.set_current_comparison(comparison.into()));
    app.take_global_redraw_request();
    assert_busy(request);
}

#[track_caller]
fn poll_result(future: impl Future<Output = event::Result>) -> Poll<event::Result> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

#[track_caller]
fn assert_busy(future: impl Future<Output = event::Result>) {
    assert_matches!(poll_result(future), Poll::Ready(Err(event::Error::Busy)));
}

#[track_caller]
fn assert_ok(future: impl Future<Output = event::Result>) {
    assert_matches!(poll_result(future), Poll::Ready(Ok(_)));
}

// Check each window has the fullscreen mode selected by Always On Top.
#[track_caller]
fn assert_fullscreen_modes(app: &LiveSplitOne) {
    let enabled = app.config.read(Config::always_on_top);
    for definition in app.windows() {
        assert!(
            definition.supports_fullscreen_modes,
            "stable native type regardless of mode"
        );
        let expected = if !enabled {
            FullscreenMode::Disabled
        } else if definition.key == MAIN_WINDOW_KEY {
            FullscreenMode::Overlay
        } else {
            FullscreenMode::Auxiliary
        };
        assert_eq!(definition.fullscreen_mode, expected);
    }
}

#[track_caller]
fn assert_hotkeys_suspended(app: &LiveSplitOne, hotkeys: &MainWindowCommandSink) {
    assert_fullscreen_modes(app);
    assert!(app.hotkey_blocker.is_blocked());

    assert_eq!(
        app.windows()
            .iter()
            .find(|window| window.key == MAIN_WINDOW_KEY)
            .unwrap()
            .window_level,
        WindowLevel::Normal,
    );

    assert_busy(hotkeys.split_or_start());
    assert_busy(hotkeys.reset(None));
    assert_busy(hotkeys.undo_split());
    assert_busy(hotkeys.skip_split());
    assert_busy(hotkeys.toggle_pause_or_start());
    assert_busy(hotkeys.undo_all_pauses());
    assert_busy(hotkeys.switch_to_previous_comparison());
    assert_busy(hotkeys.switch_to_next_comparison());
    assert_busy(hotkeys.toggle_timing_method());
}

#[track_caller]
fn assert_restored(app: &LiveSplitOne) {
    assert_fullscreen_modes(app);
    assert!(!app.hotkey_blocker.is_blocked());

    assert_eq!(
        app.windows()
            .iter()
            .find(|window| window.key == MAIN_WINDOW_KEY)
            .unwrap()
            .window_level,
        WindowLevel::AlwaysOnTop,
    );
}

// Change Always On Top in the test configuration without saving preferences.
#[track_caller]
fn set_always_on_top(app: &LiveSplitOne, enabled: bool) {
    // Update only the in-memory fixture, without persisting Settings to the
    // user's configuration. The real window definition reads this shared value.
    app.config.update(|config| {
        let mut saved = serde_json::to_value(&*config).unwrap();
        saved["settings"]["always_on_top"] = enabled.into();
        *config = serde_json::from_value(saved).unwrap();
    });
}

// Check the timer has the expected window level and fullscreen modes are correct.
#[track_caller]
fn assert_main_window_level(app: &LiveSplitOne, expected: WindowLevel) {
    assert_fullscreen_modes(app);
    assert_eq!(
        app.windows()
            .iter()
            .find(|window| window.key == MAIN_WINDOW_KEY)
            .unwrap()
            .window_level,
        expected,
    );
}

// Open an editor or message dialog for the test and return its window key.
#[track_caller]
fn open_auxiliary_window(
    app: &mut LiveSplitOne,
    target: Option<(AuxiliaryWindow, WindowKey)>,
) -> WindowKey {
    if let Some((window, key)) = target {
        app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
        assert!(app.windows.contains(key));
        key
    } else {
        app.open_message_dialog(
            MAIN_WINDOW_KEY,
            String::new(),
            String::new(),
            MessageDialogKind::Info,
        )
        .expect("the dialog's owner is open")
    }
}

// Check that closing editors and dialogs leaves a disabled timer at normal level.
#[test]
fn disabled_always_on_top_stays_normal_after_editors_and_dialogs_close() {
    for target in AUXILIARY_WINDOWS.into_iter().map(Some).chain([None]) {
        let (mut app, hotkeys, _) = application();
        set_always_on_top(&app, false);
        assert_main_window_level(&app, WindowLevel::Normal);

        let key = open_auxiliary_window(&mut app, target);
        assert_hotkeys_suspended(&app, &hotkeys);
        app.close_window(key);

        assert!(!app.hotkey_blocker.is_blocked());
        assert_main_window_level(&app, WindowLevel::Normal);
    }
}

// Check that closing an auxiliary window restores the latest Always On Top setting.
#[test]
fn closing_an_auxiliary_window_restores_the_latest_always_on_top_setting() {
    for target in AUXILIARY_WINDOWS.into_iter().map(Some).chain([None]) {
        for enabled in [false, true] {
            let (mut app, hotkeys, _) = application();
            set_always_on_top(&app, !enabled);
            let key = open_auxiliary_window(&mut app, target);
            assert_hotkeys_suspended(&app, &hotkeys);

            // A preference change while editing must neither promote the
            // blocked timer nor restore a stale topmost value on dismissal.
            set_always_on_top(&app, enabled);
            assert_hotkeys_suspended(&app, &hotkeys);
            app.close_window(key);

            assert!(!app.hotkey_blocker.is_blocked());
            assert_main_window_level(
                &app,
                if enabled {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                },
            );
        }
    }
}

#[test]
fn every_auxiliary_window_suspends_only_hotkeys_and_matches_topmost() {
    for (window, key) in AUXILIARY_WINDOWS {
        let (mut app, hotkeys, auto_splitter) = application();
        assert_restored(&app);
        app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
        assert_hotkeys_suspended(&app, &hotkeys);

        if key == SPLITS_EDITOR_WINDOW_KEY {
            assert_busy(auto_splitter.start());
            assert_busy(auto_splitter.split_or_start());
            assert_busy(auto_splitter.toggle_pause_or_start());
            assert_eq!(
                auto_splitter.get_timer().current_phase(),
                TimerPhase::NotRunning
            );
            assert!(app.on_window_close_requested(key));
            assert_ok(auto_splitter.start());
            app.handle_main_window_command(MainWindowCommand::OpenWindow(
                AuxiliaryWindow::SplitsEditor,
            ));
            assert!(!app.windows.contains(key));
            continue;
        }

        // Auto-splitter mutations, including Start, retain ordinary semantics
        // while editing. No broad application-window blocker is attached.
        assert_ok(auto_splitter.start());
        assert_ok(auto_splitter.initialize_game_time());
        assert_ok(auto_splitter.set_game_time(TimeSpan::from_seconds(10.0)));
        assert_ok(auto_splitter.set_custom_variable("fixture.variable".into(), "value".into()));
        drop(auto_splitter.set_current_timing_method(TimingMethod::GameTime));
        app.take_global_redraw_request();

        assert_eq!(
            auto_splitter.get_timer().current_phase(),
            TimerPhase::Running
        );

        assert_eq!(
            auto_splitter.get_timer().current_timing_method(),
            TimingMethod::GameTime
        );

        for active in [false, true, false] {
            app.on_activation_changed(active);
            assert_hotkeys_suspended(&app, &hotkeys);
        }

        assert!(app.on_window_close_requested(key));
        app.on_window_closed(key);
        assert_restored(&app);
        assert_ok(hotkeys.pause());
    }
}

#[test]
fn nested_dialogs_and_multiple_editors_keep_hotkeys_suspended() {
    for apply_layout in [false, true] {
        let (mut app, hotkeys, auto_splitter) = application();

        for window in [AuxiliaryWindow::Settings, AuxiliaryWindow::LayoutEditor] {
            app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
        }

        let parent = app
            .open_message_dialog(
                SETTINGS_WINDOW_KEY,
                String::new(),
                String::new(),
                MessageDialogKind::Error,
            )
            .expect("the dialog's owner is open");

        let child = app
            .open_message_dialog(
                parent,
                String::new(),
                String::new(),
                MessageDialogKind::Info,
            )
            .expect("the dialog's owner is open");
        assert_hotkeys_suspended(&app, &hotkeys);
        assert_ok(auto_splitter.start());

        app.close_window(child);
        assert_hotkeys_suspended(&app, &hotkeys);
        app.close_window(parent);
        assert_hotkeys_suspended(&app, &hotkeys);
        app.close_window(SETTINGS_WINDOW_KEY);
        assert_hotkeys_suspended(&app, &hotkeys);
        app.close_layout_editor(apply_layout);
        assert_restored(&app);
        assert_ok(hotkeys.pause());
    }
}

#[test]
fn owner_teardown_does_not_restore_hotkeys_while_another_window_remains() {
    let (mut app, hotkeys, _) = application();

    for window in [AuxiliaryWindow::Settings, AuxiliaryWindow::About] {
        app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
    }

    let parent = app
        .open_message_dialog(
            SETTINGS_WINDOW_KEY,
            String::new(),
            String::new(),
            MessageDialogKind::Error,
        )
        .expect("the dialog's owner is open");

    app.open_message_dialog(
        parent,
        String::new(),
        String::new(),
        MessageDialogKind::Info,
    );

    app.close_window(SETTINGS_WINDOW_KEY);
    assert!(!app.windows.has_dialogs() && app.windows.ownership().is_empty());
    assert_hotkeys_suspended(&app, &hotkeys);
    app.close_window(ABOUT_WINDOW_KEY);
    assert_restored(&app);
    assert_ok(hotkeys.start());
}

#[test]
fn queued_hotkeys_are_rejected_but_auto_splitter_resets_and_timing_changes_pass() {
    // Only windows that may open during an attempt can suspend an already
    // queued reset. The full splits editor rejects opening in this phase.
    for target in AUXILIARY_WINDOWS
        .into_iter()
        .filter(|(_, key)| *key != SPLITS_EDITOR_WINDOW_KEY)
        .map(Some)
        .chain([None])
    {
        let (mut app, hotkeys, auto_splitter) = application();
        assert_ok(auto_splitter.start());
        let mut hotkey_reset = hotkeys.reset(None);
        let mut auto_reset = auto_splitter.reset(None);
        drop(hotkeys.set_current_timing_method(TimingMethod::RealTime));
        drop(auto_splitter.set_current_timing_method(TimingMethod::GameTime));

        let key = if let Some((window, key)) = target {
            app.handle_main_window_command(MainWindowCommand::OpenWindow(window));
            key
        } else {
            app.open_message_dialog(
                MAIN_WINDOW_KEY,
                String::new(),
                String::new(),
                MessageDialogKind::Info,
            )
            .expect("the dialog's owner is open")
        };

        app.take_global_redraw_request();
        assert_busy(&mut hotkey_reset);
        assert_ok(&mut auto_reset);

        assert_eq!(
            auto_splitter.get_timer().current_phase(),
            TimerPhase::NotRunning
        );

        assert_eq!(
            auto_splitter.get_timer().current_timing_method(),
            TimingMethod::GameTime
        );

        assert!(app.pending_main_window_commands.drain().next().is_none());

        app.close_window(key);
        app.take_global_redraw_request();
        assert_restored(&app);

        assert_eq!(
            auto_splitter.get_timer().current_phase(),
            TimerPhase::NotRunning
        );

        assert_ok(hotkeys.start());
    }
}

#[test]
fn a_reset_question_rejects_only_another_reset_and_in_flight_hotkeys() {
    let (mut app, hotkeys, auto_splitter) = application();
    assert_ok(auto_splitter.start());
    assert_ok(auto_splitter.initialize_game_time());
    assert_ok(auto_splitter.set_game_time(TimeSpan::from_seconds(10.0)));
    assert_ok(auto_splitter.split());

    assert!(
        auto_splitter
            .get_timer()
            .current_attempt_has_new_best_times()
    );

    let mut first_reset = auto_splitter.reset(None);
    let mut second_reset = auto_splitter.reset(None);
    drop(hotkeys.set_current_timing_method(TimingMethod::RealTime));
    drop(auto_splitter.set_current_timing_method(TimingMethod::GameTime));

    app.take_global_redraw_request();
    assert_eq!(app.pending.workflow_dialogs().len(), 1);
    assert!(poll_result(&mut first_reset).is_pending());
    assert_busy(&mut second_reset);
    assert_hotkeys_suspended(&app, &hotkeys);
    assert_eq!(auto_splitter.get_timer().current_phase(), TimerPhase::Ended);

    assert_eq!(
        auto_splitter.get_timer().current_timing_method(),
        TimingMethod::GameTime
    );

    assert_ok(auto_splitter.set_custom_variable("fixture.variable".into(), "updated".into()));
    assert!(app.pending_main_window_commands.drain().next().is_none());

    let question = *app.pending.workflow_dialogs().iter().next().unwrap();
    assert!(app.on_window_close_requested(question));
    app.on_window_closed(question);
    assert!(app.pending.workflow_dialogs().is_empty());
    assert_eq!(
        poll_result(&mut first_reset),
        Poll::Ready(Err(event::Error::RunnerDecidedAgainstReset))
    );
    assert_eq!(auto_splitter.get_timer().current_phase(), TimerPhase::Ended);

    let mut retry = auto_splitter.reset(Some(false));
    app.take_global_redraw_request();
    assert_ok(&mut retry);
}

#[test]
fn a_queued_or_answered_reset_cannot_reset_a_later_attempt() {
    use crate::{app::tests::support::respond, localization::Label};
    use livesplit_gui::{FontContext, graphics::text::FontMgr};

    for answer_was_pending in [false, true] {
        let (mut app, _, sink) = application();
        assert_ok(sink.start());
        assert_ok(sink.split());
        let mut question = sink.reset(None);
        if answer_was_pending {
            app.take_global_redraw_request();
            assert_eq!(app.pending.workflow_dialogs().len(), 1);
        }
        assert_ok(sink.reset(Some(true)));
        assert_ok(sink.start());
        if answer_was_pending {
            respond(&mut app, &FontContext::new(FontMgr::new()), Label::Yes);
        }
        app.take_global_redraw_request();
        assert_busy(&mut question);
        assert!(app.pending.workflow_dialogs().is_empty());
        assert_eq!(sink.get_timer().current_phase(), TimerPhase::Running);
        assert_eq!(sink.get_timer().run().attempt_count(), 2);
    }
}

#[test]
fn explicit_reset_decisions_record_or_discard_before_returning() {
    for record in [false, true] {
        let (mut app, hotkeys, _) = application();
        assert_ok(hotkeys.start());
        assert_ok(hotkeys.split());
        assert!(hotkeys.get_timer().current_attempt_has_new_best_times());
        assert_ok(hotkeys.reset(Some(record)));

        let timer = hotkeys.get_timer();
        assert_eq!(timer.current_phase(), TimerPhase::NotRunning);
        assert_eq!(timer.run().attempt_history().len(), usize::from(record));
        assert_eq!(
            timer
                .run()
                .segment(0)
                .personal_best_split_time()
                .real_time
                .is_some(),
            record
        );
        drop(timer);
        app.take_global_redraw_request();
        assert!(app.pending.workflow_dialogs().is_empty());
    }
}

#[test]
fn an_undecided_reset_can_open_a_question_while_settings_is_open() {
    let (mut app, hotkeys, auto_splitter) = application();
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::Settings));
    assert_ok(auto_splitter.start());
    assert_ok(auto_splitter.initialize_game_time());
    assert_ok(auto_splitter.set_game_time(TimeSpan::from_seconds(10.0)));
    assert_ok(auto_splitter.split());
    let mut reset = auto_splitter.reset(None);
    app.take_global_redraw_request();

    assert!(app.windows.contains(SETTINGS_WINDOW_KEY));
    assert_eq!(app.pending.workflow_dialogs().len(), 1);
    assert!(poll_result(&mut reset).is_pending());
    assert_hotkeys_suspended(&app, &hotkeys);
    assert_ok(auto_splitter.set_custom_variable("fixture.variable".into(), "updated".into()));

    drop(app);
    assert_eq!(
        poll_result(&mut reset),
        Poll::Ready(Err(event::Error::RunnerDecidedAgainstReset))
    );
    assert_eq!(auto_splitter.get_timer().current_phase(), TimerPhase::Ended);
}
