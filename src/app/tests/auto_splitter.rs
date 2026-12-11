//! Windowless editor transactions with a running, local WebAssembly fixture.
//! Only the test timer receives commands. Catalog and network tasks stay idle.

use crate::{
    app::{LiveSplitOne, tests::support},
    integrations::auto_splitter_catalog::prepare_local,
    localization::{Label, resolve},
    storage::config::Config,
    timer::commands::MainWindowCommandSink,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand, SplitsEditorWindowCommand},
        menu::model::Command,
        windows::{AUTO_SPLITTER_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY, WindowContent},
    },
};
use livesplit_core::{
    Lang, Run, SharedTimer, StoredAutoSplitterSettings, TimerPhase,
    auto_splitting::{Runtime, settings::Value},
    event::CommandSink,
};
use livesplit_gui::{
    AccessibilityTreeState, Application, BackgroundExecutor, FontContext, PopupCommandQueue,
    ScrollFrame, Window, WindowKey,
    accesskit::{Action, ActionRequest, Role, TreeId},
    dispatch_accessibility_action,
    graphics::text::FontMgr,
    widgets::Event,
};
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use tokio::runtime::Builder;

// The first update registers Routes (level 0), Route (off), Nested (level 2)
// and Boss (on). A mutable global skips later registrations so value-only
// refreshes retain the same widget definitions and editing handles.
const WASM: &[u8] = b"\0asm\x01\0\0\0\x01\x15\x03\x60\x05\x7f\x7f\x7f\x7f\x7f\x01\x7f\x60\x05\x7f\x7f\x7f\x7f\x7f\0\x60\0\0\
    \x02\x3c\x02\x03env\x16user_settings_add_bool\0\0\x03env\x17user_settings_add_title\0\x01\x03\x02\x01\x02\
    \x05\x03\x01\0\x01\x06\x06\x01\x7f\x01A\0\x0b\
    \x07\x13\x02\x06memory\x02\0\x06update\0\x02\
    \x0a\x40\x01\x3e\0\x23\0\x04\x40\x0f\x0bA\x01\x24\0\
    A\0A\x06A\0A\x06A\0\x10\x01\
    A\x06A\x05A\x06A\x05A\0\x10\0\x1a\
    A\x0bA\x06A\x0bA\x06A\x02\x10\x01\
    A\x11A\x04A\x11A\x04A\x01\x10\0\x1a\x0b\
    \x0b\x1b\x01\0A\0\x0b\x15RoutesRouteNestedBoss";

#[track_caller]
fn click(app: &mut LiveSplitOne, fonts: &FontContext, role: Role, label: &str) {
    click_window(app, fonts, SPLITS_EDITOR_WINDOW_KEY, role, label);
}

#[track_caller]
fn click_window(
    app: &mut LiveSplitOne,
    fonts: &FontContext,
    key: WindowKey,
    role: Role,
    label: &str,
) {
    window_action(app, fonts, key, role, label, Action::Click);
}

/// Lay out the open window and return the nodes and routing paths for this layout.
#[track_caller]
pub fn window_tree(
    app: &mut LiveSplitOne,
    fonts: &FontContext,
    key: WindowKey,
) -> AccessibilityTreeState {
    // Fit the full editor, including its footer, without creating a surface.
    app.windows
        .get_mut(key)
        .unwrap()
        .accessibility_tree("fixture", fonts, 1000.0, 700.0)
        .unwrap()
}

#[track_caller]
fn window_action(
    app: &mut LiveSplitOne,
    fonts: &FontContext,
    key: WindowKey,
    role: Role,
    label: &str,
    action: Action,
) {
    let (tree, paths) = window_tree(app, fonts, key).into_parts();
    let (id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == role && node.label() == Some(label))
        .unwrap_or_else(|| panic!("missing {role:?} control {label:?}"));
    assert!(dispatch_accessibility_action(
        app,
        key,
        &paths[id],
        &ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        }
    ));
}

/// Enter the auto-splitter tab through the same command and tab as the user.
#[track_caller]
pub fn open_editor(app: &mut LiveSplitOne, fonts: &FontContext) {
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::SplitsEditor));
    click(
        app,
        fonts,
        Role::Tab,
        resolve(Label::AutoSplitter, app.ui_state.effective_language()),
    );
}

#[track_caller]
fn stored_settings(timer: &SharedTimer) -> StoredAutoSplitterSettings {
    timer
        .read()
        .unwrap()
        .run()
        .stored_auto_splitter_settings()
        .unwrap()
}

#[track_caller]
fn application_with_module(lang: Lang) -> (LiveSplitOne, tempfile::TempDir) {
    let mut app = support::application(lang);
    let files = install_fixture(&mut app, WASM);
    (app, files)
}

/// Install a local module that publishes settings. Keep the directory alive
/// until the editor is closed so the module path remains valid.
#[track_caller]
pub fn install_fixture(app: &mut LiveSplitOne, wasm: &[u8]) -> tempfile::TempDir {
    app.config
        .update(|config| *config = Config::session_defaults_for_test());
    let files = tempfile::tempdir().unwrap();
    let path = files.path().join("route.wasm");
    fs::write(&path, wasm).unwrap();

    let main = app.windows.main_mut().unwrap();
    let candidate = Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(prepare_local(
            path.clone(),
            main.auto_splitter_command_sink(),
            StoredAutoSplitterSettings::new(),
            main.auto_splitter_preparation(),
        ))
        .unwrap();
    main.adopt_auto_splitter(candidate);
    wait_for_widgets(&main.auto_splitting_runtime());
    files
}

#[track_caller]
fn wait_for_widgets(runtime: &Runtime<MainWindowCommandSink>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while runtime.settings_widgets().unwrap().is_empty() {
        assert!(
            Instant::now() < deadline,
            "the fixture should register its control"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn same_tick_reset_then_start_survives_the_next_ui_wake() {
    // Once on the first tick: reset, start, then register a switch. Seeing
    // the switch proves that both calls finished before we drain UI requests.
    const RESET_START: &[u8] = b"\0asm\x01\0\0\0\x01\x0d\x02\x60\0\0\x60\x05\x7f\x7f\x7f\x7f\x7f\x01\x7f\
        \x02\x42\x03\x03env\x0btimer_reset\0\0\x03env\x0btimer_start\0\0\x03env\x16user_settings_add_bool\0\x01\
        \x03\x02\x01\0\x05\x03\x01\0\x01\x06\x06\x01\x7f\x01A\0\x0b\
        \x07\x13\x02\x06memory\x02\0\x06update\0\x03\x0a\x1f\x01\x1d\0#\0\x04@\x0f\x0bA\x01$\0\x10\0\x10\x01\
        A\0A\x05A\0A\x05A\0\x10\x02\x1a\x0b\x0b\x0b\x01\0A\0\x0b\x05Ready";
    for initial in [
        TimerPhase::NotRunning,
        TimerPhase::Running,
        TimerPhase::Ended,
    ] {
        let mut app = support::application(Lang::German);
        let main = app.windows.main().unwrap();
        let timer = main.shared_timer();
        let sink = main.auto_splitter_command_sink();
        if initial != TimerPhase::NotRunning {
            drop(sink.start());
        }
        if initial == TimerPhase::Ended {
            drop(sink.split());
            assert!(timer.read().unwrap().current_attempt_has_new_best_times());
        }
        let _files = install_fixture(&mut app, RESET_START);
        let snapshot = || {
            let timer = timer.read().unwrap();
            (
                timer.current_phase(),
                timer.run().attempt_count(),
                timer.run().attempt_history().len(),
                timer
                    .run()
                    .segment(0)
                    .personal_best_split_time()
                    .real_time
                    .is_some(),
            )
        };
        let previous_attempts = usize::from(initial != TimerPhase::NotRunning);
        let expected = (
            TimerPhase::Running,
            1 + previous_attempts as u32,
            previous_attempts,
            initial == TimerPhase::Ended,
        );
        assert_eq!(
            snapshot(),
            expected,
            "immediately after the WASM tick from {initial:?}"
        );
        app.take_global_redraw_request();
        assert_eq!(
            snapshot(),
            expected,
            "after draining the UI from {initial:?}"
        );
        assert!(app.pending.workflow_dialogs().is_empty());
    }
}

#[test]
fn a_menu_reset_still_asks_about_best_times_with_a_running_module() {
    let (mut app, _files) = application_with_module(Lang::German);
    let main = app.windows.main_mut().unwrap();
    let timer = main.shared_timer();
    main.apply_menu_command(Command::StartTimer);
    main.apply_menu_command(Command::Split);
    main.apply_menu_command(Command::Reset);
    app.take_global_redraw_request();

    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
    assert_eq!(app.pending.workflow_dialogs().len(), 1);
    support::respond(&mut app, &FontContext::new(FontMgr::new()), Label::No);
    let timer = timer.read().unwrap();
    assert_eq!(timer.current_phase(), TimerPhase::NotRunning);
    assert!(timer.run().attempt_history().is_empty());
}

#[test]
fn saving_a_completed_reset_preserves_the_attempt_at_the_time_of_the_save() {
    use crate::{storage::documents::RunFile, workflows::save_before_action::SplitsSave};

    let lang = Lang::German;
    for manual_save_after_restart in [false, true] {
        let (mut app, dir) = application_with_module(lang);
        let path = dir.path().join("current.lss");
        let main = app.windows.main_mut().unwrap();
        assert!(
            main.save_splits_to(path.clone(), SplitsSave::Current)
                .is_ok()
        );
        main.reset_saves().set_enabled(true);
        let sink = main.auto_splitter_command_sink();
        drop(sink.start());
        drop(sink.split());
        drop(sink.reset(Some(true)));
        drop(sink.start());
        if manual_save_after_restart {
            assert!(
                main.save_splits_to(path.clone(), SplitsSave::Current)
                    .is_ok()
            );
        }
        app.take_global_redraw_request();
        let run = RunFile::read(path).unwrap().into_parts().0;
        assert_eq!(
            run.attempt_count(),
            if manual_save_after_restart { 2 } else { 1 }
        );
        assert!(
            run.segment(0)
                .personal_best_split_time()
                .real_time
                .is_some()
        );
        assert_eq!(
            app.windows
                .main()
                .unwrap()
                .shared_timer()
                .read()
                .unwrap()
                .current_phase(),
            TimerPhase::Running
        );
        assert!(!app.pending.chooser_open());
    }
}

#[test]
fn quit_saves_runtime_settings_changed_before_or_during_confirmation() {
    use crate::{
        app::{
            operations::documents::tests::modify_layout,
            tests::support::{question, respond},
        },
        storage::documents::RunFile,
        workflows::save_before_action::SplitsSave,
    };
    use livesplit_gui::{QuitDecision, QuitReason, QuitResponse};

    let lang = Lang::Dutch;
    let fonts = FontContext::new(FontMgr::new());
    for during_layout_question in [false, true] {
        let (mut app, dir) = application_with_module(lang);
        let path = dir.path().join("current.lss");
        let main = app.windows.main_mut().unwrap();
        let runtime = main.auto_splitting_runtime();
        assert!(main.save_layout_to(dir.path().join("current.ls1l")).is_ok());
        assert!(
            main.save_splits_to(path.clone(), SplitsSave::Current)
                .is_ok()
        );
        let earlier_quit = during_layout_question.then(|| {
            modify_layout(&app);
            app.on_quit_requested(QuitReason::Application)
        });

        let mut map = runtime.settings_map().unwrap();
        map.insert("Route".into(), Value::Bool(true));
        runtime.set_settings_map(map).unwrap();
        let QuitResponse::Deferred(quit) =
            earlier_quit.unwrap_or_else(|| app.on_quit_requested(QuitReason::Application))
        else {
            panic!("an unsaved runtime setting or layout must defer quitting");
        };
        if during_layout_question {
            respond(&mut app, &fonts, Label::Yes);
        }
        let key = question(&app);
        assert_eq!(
            app.windows.get_mut(key).unwrap().definition(None).title,
            resolve(Label::SaveSplitsQuestionTitle, lang)
        );
        respond(&mut app, &fonts, Label::Yes);
        assert_eq!(quit.decision(), Some(QuitDecision::Allowed));
        let run = RunFile::read(path).unwrap().into_parts().0;
        assert_eq!(
            run.stored_auto_splitter_settings()
                .unwrap()
                .settings_map()
                .get("Route"),
            Some(&Value::Bool(true))
        );
    }
}

#[test]
fn cancel_close_and_ok_own_settings_reset_and_module_deactivation() {
    let lang = Lang::French;
    let (mut app, _files) = application_with_module(lang);
    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    app.background = Some(executor);
    let main = app.windows.main().unwrap();
    let timer = main.shared_timer();
    let runtime = main.auto_splitting_runtime();
    let path = runtime.loaded_path().unwrap();
    timer.write().unwrap().mark_as_unmodified();
    let original = stored_settings(&timer);
    let fonts = FontContext::new(FontMgr::new());
    for cancel_button in [true, false] {
        open_editor(&mut app, &fonts);
        click(&mut app, &fonts, Role::Switch, "Route");
        assert_eq!(
            runtime.settings_map().unwrap().get("Route"),
            Some(&Value::Bool(true))
        );
        click(
            &mut app,
            &fonts,
            Role::Button,
            resolve(Label::DeactivateAutoSplitter, lang),
        );
        assert_eq!(runtime.loaded_path().as_ref(), Some(&path));
        if cancel_button {
            click(&mut app, &fonts, Role::Button, resolve(Label::Cancel, lang));
        } else {
            assert!(app.on_window_close_requested(SPLITS_EDITOR_WINDOW_KEY));
        }
        assert!(app.windows.splits_editor().is_none());
        assert!(runtime.settings_map().unwrap().is_empty());
        let timer = timer.read().unwrap();
        assert_eq!(
            timer.run().stored_auto_splitter_settings().unwrap(),
            original
        );
        assert!(!timer.run().has_been_modified());
    }

    open_editor(&mut app, &fonts);
    click(&mut app, &fonts, Role::Switch, "Route");
    click(&mut app, &fonts, Role::Switch, "Route");
    // OK must preserve a module-side write after the last editor poll, along
    // with the user's explicit choice to return to the widget default.
    let mut map = runtime.settings_map().unwrap();
    for (key, text) in [("empty", ""), ("spaces", "  ")] {
        map.insert(key.into(), Value::String(text.into()));
    }
    runtime.set_settings_map(map.clone()).unwrap();
    // A rejected replacement leaves the draft available for correction.
    app.handle_splits_editor_command(SplitsEditorWindowCommand::Apply {
        run: Box::new(Run::new()),
    });
    assert!(app.windows.splits_editor().is_some());
    assert_eq!(runtime.settings_map().unwrap(), map);
    let error = support::question(&app);
    app.close_window(error);
    click(&mut app, &fonts, Role::Button, resolve(Label::Ok, lang));
    assert_eq!(map.get("Route"), Some(&Value::Bool(false)));
    assert_eq!(runtime.settings_map().unwrap(), map);
    assert_eq!(stored_settings(&timer).settings_map(), &map);

    for (action, reset) in [(Label::Cancel, false), (Label::Ok, true)] {
        open_editor(&mut app, &fonts);
        click(
            &mut app,
            &fonts,
            Role::Button,
            resolve(Label::ResetToDefaults, lang),
        );
        assert!(runtime.settings_map().unwrap().is_empty());
        click(&mut app, &fonts, Role::Button, resolve(action, lang));
        let stored = stored_settings(&timer);
        assert_eq!(stored.settings_map().is_empty(), reset);
        assert_eq!(stored.settings_map(), &runtime.settings_map().unwrap());
    }

    open_editor(&mut app, &fonts);
    click(&mut app, &fonts, Role::Switch, "Route");
    click(
        &mut app,
        &fonts,
        Role::Button,
        resolve(Label::DeactivateAutoSplitter, lang),
    );
    click(&mut app, &fonts, Role::Button, resolve(Label::Ok, lang));
    assert!(runtime.loaded_path().is_none());
    let stored = stored_settings(&timer);
    assert!(stored.script_path().is_none());
    assert_eq!(stored.settings_map().get("Route"), Some(&Value::Bool(true)));
}

#[test]
fn accepting_an_unrelated_edit_preserves_unloaded_module_data_verbatim() {
    let lang = Lang::German;
    let mut app = support::application(lang);
    let main = app.windows.main_mut().unwrap();
    let mut run = main.current_run();
    // Other frontends can store XML that the ASR settings schema does not own.
    let original = "<Custom><Route version='1'>  </Route></Custom>";
    *run.auto_splitter_settings_mut() = original.into();
    main.replace_run(run).unwrap();
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::SplitsEditor));
    click(
        &mut app,
        &FontContext::new(FontMgr::new()),
        Role::Button,
        resolve(Label::Ok, lang),
    );
    assert_eq!(
        app.windows
            .main()
            .unwrap()
            .current_run()
            .auto_splitter_settings(),
        original
    );
}

#[test]
fn settings_apply_and_cancel_preserve_the_attempt_and_module() {
    let lang = Lang::German;
    let (mut app, _files) = application_with_module(lang);
    let fonts = FontContext::new(FontMgr::new());
    let main = app.windows.main().unwrap();
    let sink = main.auto_splitter_command_sink();
    let timer = main.shared_timer();
    let runtime = main.auto_splitting_runtime();
    let key = AUTO_SPLITTER_WINDOW_KEY;

    // Use the same menu dispatch as a user. Starting while the settings are
    // open must be possible, just like opening them after an attempt starts.
    let update = app
        .windows
        .main_mut()
        .unwrap()
        .apply_menu_command(Command::AutoSplitter);
    app.apply_update(update);
    assert!(app.windows.contains(key));
    assert!(!app.windows.contains(SPLITS_EDITOR_WINDOW_KEY));
    assert!(app.hotkey_blocker.is_blocked());
    for focused in [false, true] {
        let update = app
            .windows
            .get_mut(key)
            .unwrap()
            .dispatch_event(Event::WindowFocused(focused));
        app.apply_update(update);
        assert_eq!(app.hotkey_blocker.is_blocked(), focused);
    }

    drop(sink.start());
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
    let attempt = timer.read().unwrap().run().attempt_count();

    for expected in [true, false] {
        click_window(&mut app, &fonts, key, Role::Switch, "Route");
        assert_eq!(
            runtime.settings_map().unwrap().get("Route"),
            Some(&Value::Bool(expected))
        );
        click_window(
            &mut app,
            &fonts,
            key,
            Role::Button,
            resolve(Label::Apply, lang),
        );
        assert!(app.windows.contains(key));
        assert_eq!(
            runtime.settings_map().unwrap().get("Route"),
            Some(&Value::Bool(expected))
        );
        assert_eq!(
            stored_settings(&timer).settings_map(),
            &runtime.settings_map().unwrap()
        );
        let timer = timer.read().unwrap();
        assert_eq!(timer.current_phase(), TimerPhase::Running);
        assert_eq!(timer.current_split_index(), Some(0));
        assert_eq!(timer.run().attempt_count(), attempt);
    }

    click_window(&mut app, &fonts, key, Role::Switch, "Route");
    click_window(
        &mut app,
        &fonts,
        key,
        Role::Button,
        resolve(Label::Cancel, lang),
    );
    assert_eq!(
        runtime.settings_map().unwrap().get("Route"),
        Some(&Value::Bool(false))
    );

    let update = app
        .windows
        .main_mut()
        .unwrap()
        .apply_menu_command(Command::AutoSplitter);
    app.apply_update(update);
    assert!(app.windows.contains(key));
    click_window(&mut app, &fonts, key, Role::Switch, "Route");
    assert!(app.on_window_close_requested(key));
    assert_eq!(
        stored_settings(&timer).settings_map().get("Route"),
        Some(&Value::Bool(false))
    );
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
}

#[track_caller]
fn choose_heading_action(
    app: &mut LiveSplitOne,
    fonts: &FontContext,
    popups: &PopupCommandQueue,
    key: WindowKey,
    heading: &str,
    item: Label,
) {
    let label = resolve(item, app.ui_state.effective_language());
    window_action(
        app,
        fonts,
        key,
        Role::Button,
        heading,
        Action::ShowContextMenu,
    );
    let owner = app.windows.get_mut(key).unwrap();
    let update = owner.dispatch_event(Event::Frame {
        now: Instant::now(),
        window: &Window::for_popup_test(),
        scroll: ScrollFrame::for_widget_test(),
    });
    app.apply_update(update);
    let result = popups
        .select_menu_item_for_test(label)
        .expect("the focused heading offers the requested menu item");
    let update = app
        .windows
        .get_mut(key)
        .unwrap()
        .dispatch_event(Event::PopupResult(&result));
    app.apply_update(update);

    let (tree, _) = window_tree(app, fonts, key).into_parts();
    let (_, focused) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(focused.label(), Some(heading));
}

#[test]
fn heading_menu_applies_and_cancels_through_both_editors() {
    let lang = Lang::German;
    let fonts = FontContext::new(FontMgr::new());
    let popups = PopupCommandQueue::new();
    let mut app = support::application_with_popups(lang, &popups);
    let _files = install_fixture(&mut app, WASM);
    let runtime = app.windows.main().unwrap().auto_splitting_runtime();

    // Hide the nested switch. Both editors still edit the whole subtree
    // through the parent, including while that parent itself is collapsed.
    let key = AUTO_SPLITTER_WINDOW_KEY;
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::AutoSplitter));
    let apply = resolve(Label::Apply, lang);
    let apply_enabled = |app: &mut LiveSplitOne| {
        let (tree, _) = window_tree(app, &fonts, key).into_parts();
        tree.nodes.iter().any(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(apply) && !node.is_disabled()
        })
    };
    assert!(!apply_enabled(&mut app));
    choose_heading_action(
        &mut app,
        &fonts,
        &popups,
        key,
        "Nested",
        Label::CollapseSection,
    );
    choose_heading_action(&mut app, &fonts, &popups, key, "Routes", Label::DisableAll);
    assert!(apply_enabled(&mut app));
    click_window(
        &mut app,
        &fonts,
        key,
        Role::Button,
        resolve(Label::Apply, lang),
    );
    let applied = runtime.settings_map().unwrap();
    assert_eq!(applied.get("Boss"), Some(&Value::Bool(false)));
    assert_eq!(applied.get("Route"), None);
    choose_heading_action(&mut app, &fonts, &popups, key, "Routes", Label::EnableAll);
    click_window(&mut app, &fonts, key, Role::Switch, "Route");
    assert_eq!(
        runtime.settings_map().unwrap().get("Route"),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        runtime.settings_map().unwrap().get("Boss"),
        Some(&Value::Bool(true))
    );
    click_window(
        &mut app,
        &fonts,
        key,
        Role::Button,
        resolve(Label::Cancel, lang),
    );
    assert_eq!(runtime.settings_map().unwrap(), applied);

    let key = SPLITS_EDITOR_WINDOW_KEY;
    for accept in [false, true] {
        open_editor(&mut app, &fonts);
        choose_heading_action(
            &mut app,
            &fonts,
            &popups,
            key,
            "Routes",
            Label::CollapseSection,
        );
        choose_heading_action(&mut app, &fonts, &popups, key, "Routes", Label::EnableAll);
        choose_heading_action(
            &mut app,
            &fonts,
            &popups,
            key,
            "Routes",
            Label::ExpandSection,
        );
        click(&mut app, &fonts, Role::Switch, "Route");
        let edited = runtime.settings_map().unwrap();
        assert_eq!(edited.get("Route"), Some(&Value::Bool(false)));
        assert_eq!(edited.get("Boss"), Some(&Value::Bool(true)));
        let finish = if accept { Label::Ok } else { Label::Cancel };
        click(&mut app, &fonts, Role::Button, resolve(finish, lang));
        assert_eq!(
            &runtime.settings_map().unwrap(),
            if accept { &edited } else { &applied }
        );
    }
}

#[test]
fn bulk_edits_to_a_prepared_module_are_private_until_accepted() {
    use crate::timer::auto_splitter::{
        draft::{AcceptedAutoSplitter, ModuleDraft},
        prepared::PreparedAutoSplitter,
    };

    let (app, files) = application_with_module(Lang::English);
    let main = app.windows.main().unwrap();
    let current = main.auto_splitting_runtime();
    let original = current.settings_map().unwrap();
    let replacement = files.path().join("replacement.wasm");
    fs::write(&replacement, WASM).unwrap();

    for accept in [false, true] {
        let mut candidate =
            PreparedAutoSplitter::load(replacement.clone(), main.auto_splitter_command_sink())
                .unwrap();
        candidate.start_preview();
        wait_for_widgets(candidate.runtime());
        let mut draft = ModuleDraft::Prepared(candidate);
        assert!(draft.set_section_enabled("Routes", true));
        assert!(!draft.set_section_enabled("Nested", true));
        let edited = draft.settings().unwrap();
        assert_eq!(edited.get("Route"), Some(&Value::Bool(true)));
        assert_eq!(edited.get("Boss"), None);
        if accept {
            let AcceptedAutoSplitter::Activate(candidate) = draft.commit() else {
                panic!("accepting a replacement must transfer the edited runtime");
            };
            assert_eq!(candidate.activate().settings_map().unwrap(), edited);
        } else {
            drop(draft);
        }
        assert_eq!(current.settings_map().unwrap(), original);
    }
}

#[test]
fn bulk_edits_share_the_draft_boundary_with_individual_edits_and_module_writes() {
    use crate::timer::auto_splitter::draft::ModuleDraft;

    let (app, _files) = application_with_module(Lang::French);
    let runtime = app.windows.main().unwrap().auto_splitting_runtime();
    let mut draft = ModuleDraft::current(runtime.clone());

    assert!(draft.set_section_enabled("Routes", false));
    let accepted = runtime.settings_map().unwrap();
    assert_eq!(accepted.get("Route"), None);
    assert_eq!(accepted.get("Boss"), Some(&Value::Bool(false)));
    draft.apply_current();

    assert!(draft.set_section_enabled("Routes", true));
    assert!(!draft.set_section_enabled("Nested", true));
    let enabled = runtime.settings_map().unwrap();
    assert_eq!(enabled.get("Route"), Some(&Value::Bool(true)));
    assert_eq!(enabled.get("Boss"), Some(&Value::Bool(true)));
    draft.set("Boss", Value::Bool(false));
    let mut live = runtime.settings_map().unwrap();
    assert_eq!(live.get("Boss"), Some(&Value::Bool(false)));
    live.insert("module".into(), Value::I64(1));
    runtime.set_settings_map(live).unwrap();
    drop(draft);

    let mut expected = accepted;
    expected.insert("module".into(), Value::I64(1));
    assert_eq!(runtime.settings_map().unwrap(), expected);
}

#[test]
fn module_writes_refresh_the_same_control_and_survive_cancel() {
    use crate::{
        timer::auto_splitter::draft::ModuleDraft,
        ui::{
            auto_splitter_form::{AutoSplitterSettingBinding, AutoSplitterSettingsEditor},
            windows::editors::splits::shell::action::SplitsEditorAction,
        },
    };

    let lang = Lang::French;
    let (app, _files) = application_with_module(lang);
    let runtime = app.windows.main().unwrap().auto_splitting_runtime();
    let appearance = app.ui_state.appearance.reader().get();
    let mut module = ModuleDraft::current(runtime.clone());
    let mut form = AutoSplitterSettingsEditor::<SplitsEditorAction>::new(runtime.loaded_path());
    assert!(form.sync(&mut module, lang, appearance).structure_changed);
    let Some(AutoSplitterSettingBinding::Bool { handle, .. }) = form
        .bindings
        .iter()
        .find(|binding| binding.key() == "Route")
    else {
        panic!("the fixture registers the Route switch");
    };
    let switch = handle.clone();

    switch.set(true);
    let (key, value) = form.pending_change().unwrap();
    module.set(&key, value);
    form.sync(&mut module, lang, appearance);
    assert_eq!(
        runtime.settings_map().unwrap().get("Route"),
        Some(&Value::Bool(true))
    );

    // Simulate two stores by the module. Even though the second value matches
    // the user's former edit, observing the first relinquishes ownership. The
    // retained handle must update without a widget rebuild or another edit.
    for value in [false, true] {
        let mut map = runtime.settings_map().unwrap();
        map.insert("Route".into(), Value::Bool(value));
        runtime.set_settings_map(map).unwrap();
        let update = form.sync(&mut module, lang, appearance);
        assert!(update.values_changed);
        assert!(!update.structure_changed);
        assert_eq!(switch.get(), value);
        assert!(form.pending_change().is_none());
    }

    drop(module);
    assert_eq!(
        runtime.settings_map().unwrap().get("Route"),
        Some(&Value::Bool(true))
    );
}

#[test]
fn cancelling_reset_preserves_module_writes_after_the_last_refresh() {
    let lang = Lang::German;
    let (mut app, _files) = application_with_module(lang);
    let fonts = FontContext::new(FontMgr::new());
    let main = app.windows.main().unwrap();
    let timer = main.shared_timer();
    let runtime = main.auto_splitting_runtime();
    let mut original = runtime.settings_map().unwrap();
    original.insert("Route".into(), Value::Bool(true));
    original.insert("module".into(), Value::I64(1));
    runtime.set_settings_map(original.clone()).unwrap();
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::AutoSplitter));
    click_window(
        &mut app,
        &fonts,
        AUTO_SPLITTER_WINDOW_KEY,
        Role::Button,
        resolve(Label::ResetToDefaults, lang),
    );
    assert!(runtime.settings_map().unwrap().is_empty());
    // A save can take a snapshot during editing. Cancel must recover the
    // removed user value, while keeping both the module's new and rewritten keys.
    runtime.store_settings();
    let mut changed = runtime.settings_map().unwrap();
    changed.insert("module".into(), Value::I64(2));
    changed.insert("new".into(), Value::I64(3));
    runtime.set_settings_map(changed.clone()).unwrap();
    click_window(
        &mut app,
        &fonts,
        AUTO_SPLITTER_WINDOW_KEY,
        Role::Button,
        resolve(Label::Cancel, lang),
    );
    changed.insert("Route".into(), Value::Bool(true));
    assert_eq!(runtime.settings_map().unwrap(), changed);
    assert_eq!(stored_settings(&timer).settings_map(), &changed);
}

#[test]
fn menu_opens_setup_only_while_idle_when_no_module_is_loaded() {
    let lang = Lang::French;
    let mut app = support::application(lang);
    let fonts = FontContext::new(FontMgr::new());
    let update = app
        .windows
        .main_mut()
        .unwrap()
        .apply_menu_command(Command::AutoSplitter);
    app.apply_update(update);
    let (tree, _) = app
        .windows
        .splits_editor_mut()
        .unwrap()
        .accessibility_tree("setup", &fonts, 1000.0, 700.0)
        .unwrap()
        .into_parts();
    assert!(tree.nodes.iter().any(|(_, node)| node.role() == Role::Tab
        && node.label() == Some(resolve(Label::AutoSplitter, lang))
        && node.is_selected() == Some(true)));
    app.close_window(SPLITS_EDITOR_WINDOW_KEY);
    let main = app.windows.main_mut().unwrap();
    drop(main.auto_splitter_command_sink().start());
    assert!(
        !main
            .menu_state()
            .describe(Command::AutoSplitter, lang)
            .unwrap()
            .enabled
    );
    let stale = main.apply_menu_command(Command::AutoSplitter);
    app.apply_update(stale);
    assert!(!app.windows.contains(SPLITS_EDITOR_WINDOW_KEY));
    assert!(!app.windows.contains(AUTO_SPLITTER_WINDOW_KEY));
}

#[test]
fn the_menu_state_follows_the_settings_window_lifetime_not_its_focus() {
    let (mut app, _files) = application_with_module(Lang::English);
    let key = AUTO_SPLITTER_WINDOW_KEY;
    let closed = app.windows.main().unwrap().menu_state();
    assert!(!closed.editing_auto_splitter);

    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::AutoSplitter));
    let main = app.windows.main().unwrap();
    assert!(main.menu_state().editing_auto_splitter);
    // The application's native menu cache must notice the change too.
    assert!(!main.menu_state_matches(&closed));

    // Switching back to the game unfocuses the modeless settings window, but
    // it stays open, so the menu must keep treating it as open.
    let update = app
        .windows
        .get_mut(key)
        .unwrap()
        .dispatch_event(Event::WindowFocused(false));
    app.apply_update(update);
    assert!(
        app.windows
            .main()
            .unwrap()
            .menu_state()
            .editing_auto_splitter
    );

    app.close_window(key);
    let main = app.windows.main().unwrap();
    assert!(!main.menu_state().editing_auto_splitter);
    assert!(main.menu_state_matches(&closed));
}

#[test]
fn replacing_the_module_rejects_settings_from_the_previous_instance_at_the_same_path() {
    let lang = Lang::English;
    let (mut app, _files) = application_with_module(lang);
    let fonts = FontContext::new(FontMgr::new());
    app.handle_main_window_command(MainWindowCommand::OpenWindow(AuxiliaryWindow::AutoSplitter));
    click_window(
        &mut app,
        &fonts,
        AUTO_SPLITTER_WINDOW_KEY,
        Role::Switch,
        "Route",
    );

    let main = app.windows.main_mut().unwrap();
    let timer = main.shared_timer();
    let path = main.auto_splitting_runtime().loaded_path().unwrap();
    let candidate = Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(prepare_local(
            path,
            main.auto_splitter_command_sink(),
            StoredAutoSplitterSettings::new(),
            main.auto_splitter_preparation(),
        ))
        .unwrap();
    main.adopt_auto_splitter(candidate);
    click_window(
        &mut app,
        &fonts,
        AUTO_SPLITTER_WINDOW_KEY,
        Role::Button,
        resolve(Label::Apply, lang),
    );
    assert!(!app.windows.contains(AUTO_SPLITTER_WINDOW_KEY));
    assert!(stored_settings(&timer).settings_map().is_empty());
}
