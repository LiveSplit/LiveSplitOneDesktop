//! Windowless editor transactions with a running, local WebAssembly fixture.
//! Only the test timer receives commands. Catalog and network tasks stay idle.

use crate::{
    app::{LiveSplitOne, test_support},
    auto_splitter_catalog::prepare_local,
    config::Config,
    localization::{Label, resolve},
    window_commands::{AuxiliaryWindow, MainWindowCommand, SplitsEditorWindowCommand},
    windows::SPLITS_EDITOR_WINDOW_KEY,
};
use livesplit_core::{
    Lang, Run, SharedTimer, StoredAutoSplitterSettings, auto_splitting::settings::Value,
};
use livesplit_gui::{
    Application, BackgroundExecutor, FontContext,
    accesskit::{Action, ActionRequest, Role, TreeId},
    dispatch_accessibility_action,
    graphics::text::FontMgr,
};
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use tokio::runtime::Builder;

// The module exports memory and update(). Each tick registers a single bool,
// using "Route" as both key and description with a default of false.
const WASM: &[u8] = b"\0asm\x01\0\0\0\x01\x0d\x02`\x05\x7f\x7f\x7f\x7f\x7f\x01\x7f`\0\0\x02\x1e\x01\x03env\x16user_settings_add_bool\0\0\x03\x02\x01\x01\x05\x03\x01\0\x01\x07\x13\x02\x06memory\x02\0\x06update\0\x01\x0a\x11\x01\x0f\0A\0A\x05A\0A\x05A\0\x10\0\x1a\x0b\x0b\x0b\x01\0A\0\x0b\x05Route";

#[track_caller]
fn click(app: &mut LiveSplitOne, fonts: &FontContext, role: Role, label: &str) {
    let key = SPLITS_EDITOR_WINDOW_KEY;
    // Fit the full editor, including its footer, without creating a surface.
    let (tree, paths) = app
        .window_mut(key)
        .unwrap()
        .accessibility_tree("fixture", fonts, 1000.0, 700.0)
        .unwrap()
        .into_parts();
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
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        }
    ));
}

#[track_caller]
fn open_editor(app: &mut LiveSplitOne, fonts: &FontContext) {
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
    let mut app = test_support::application(lang);
    app.config
        .update(|config| *config = Config::session_defaults_for_test());
    let files = tempfile::tempdir().unwrap();
    let path = files.path().join("route.wasm");
    fs::write(&path, WASM).unwrap();

    let main = app.main_window.as_mut().unwrap();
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
    let runtime = main.auto_splitting_runtime();
    let deadline = Instant::now() + Duration::from_secs(5);
    while runtime.settings_widgets().unwrap().is_empty() {
        assert!(
            Instant::now() < deadline,
            "the fixture should register its control"
        );
        thread::sleep(Duration::from_millis(5));
    }

    (app, files)
}

#[test]
fn cancel_close_and_ok_own_settings_reset_and_module_deactivation() {
    let lang = Lang::French;
    let (mut app, _files) = application_with_module(lang);
    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    app.background = Some(executor);
    let main = app.main_window.as_ref().unwrap();
    let timer = main.shared_timer();
    let runtime = main.auto_splitting_runtime();
    let path = runtime.loaded_path().unwrap();
    timer.write().unwrap().mark_as_unmodified();
    let original = stored_settings(&timer);
    let fonts = FontContext::new(FontMgr::new());
    for cancel_button in [true, false] {
        open_editor(&mut app, &fonts);
        click(&mut app, &fonts, Role::Switch, "Route");
        // Saving during the edit must serialize the still-active module.
        app.main_window
            .as_ref()
            .unwrap()
            .sync_live_auto_splitter_settings_into_timer();
        assert!(runtime.settings_map().unwrap().is_empty());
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
        assert!(app.splits_editor.is_none());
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
    // Simulate a module-side write after the last editor poll. OK must merge
    // with the current map and preserve exact text and an explicit default.
    let mut map = runtime.settings_map().unwrap();
    for (key, text) in [("empty", ""), ("spaces", "  ")] {
        map.insert(key.into(), Value::String(text.into()));
    }
    runtime.set_settings_map(map.clone()).unwrap();
    // A rejected replacement leaves the draft available for correction.
    app.handle_splits_editor_command(SplitsEditorWindowCommand::Apply {
        run: Box::new(Run::new()),
    });
    assert!(app.splits_editor.is_some());
    assert_eq!(runtime.settings_map().unwrap(), map);
    let error = test_support::question(&app);
    app.close_window(error);
    click(&mut app, &fonts, Role::Button, resolve(Label::Ok, lang));
    map.insert("Route".into(), Value::Bool(false));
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
        assert_eq!(runtime.settings_map().unwrap(), map);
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
    let mut app = test_support::application(lang);
    let main = app.main_window.as_mut().unwrap();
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
        app.main_window
            .as_ref()
            .unwrap()
            .current_run()
            .auto_splitter_settings(),
        original
    );
}
