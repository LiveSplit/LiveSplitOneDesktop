//! Local candidate selection through the editor. Compilation uses temporary
//! modules and a private timer. Only an accepted candidate may publish to it.

use crate::{
    integrations::auto_splitter_catalog::{
        PreparationGate, prepare_local,
        test_support::{START_TIMER_WASM, sink},
    },
    localization::Label,
    timer::auto_splitter::draft::AcceptedAutoSplitter,
    ui::windows::{
        WindowContent, WindowWidget,
        editors::splits::{auto_splitter::catalog::tests::window, shell::action::SplitsEditorTab},
    },
};
use livesplit_core::{StoredAutoSplitterSettings, TimerPhase, auto_splitting::settings::Value};
use livesplit_gui::{
    BackgroundExecutor, FileDrop, FontContext,
    accesskit::Role,
    graphics::{Point, text::FontMgr},
    widgets::Event,
};
use std::{
    cell::Cell,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use tokio::{runtime::Builder, time};

#[test]
fn module_file_drops_prepare_immediately_and_restore_the_selection_on_invalid_content() {
    let files = tempfile::tempdir().unwrap();
    let valid = files.path().join("module.bin");
    let invalid = files.path().join("invalid.wasm");
    fs::write(&valid, START_TIMER_WASM).unwrap();
    fs::write(&invalid, b"not a module").unwrap();

    // Drive only local preparation, without scheduling catalog discovery.
    let executor = Builder::new_current_thread().enable_time().build().unwrap();
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window();
    editor.auto_splitter.catalog.local_override.set(true);
    assert!(editor.auto_splitter_edit().sync_catalog_controls());
    editor.activate_tab(SplitsEditorTab::AutoSplitter);
    editor.auto_splitter.catalog.executor =
        Some(BackgroundExecutor::for_test_runtime(executor.handle()));
    editor.auto_splitter.catalog.sink = Some(sink().0);

    let placeholder = editor.resolve(Label::AutoSplitterPathPlaceholder);
    for path in [&valid, &invalid] {
        // The picker offers All Files. A suffix neither proves nor precludes
        // a usable module; only the normal background loader can decide.
        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::TextInput && node.placeholder() == Some(placeholder)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let point = Point::new(
            (bounds.x0 + bounds.width() / 2.0) as f32,
            (bounds.y0 + bounds.height() / 2.0) as f32,
        );
        let target = Cell::new(None);
        let event = Event::FileDrop(FileDrop::new(point, path, true, &target));
        let update = editor.handle_event(event);
        assert!(target.get().is_some_and(|rect| rect.contains(point)));
        assert!(update.needs_redraw && update.message.is_none());
        let state = &editor.auto_splitter;
        assert!(state.auto_splitter_path_edit_deadline.is_none());
        assert!(state.catalog.install.is_some());

        executor.block_on(async {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !editor.take_background_result() {
                assert!(Instant::now() < deadline, "module preparation timed out");
                time::sleep(Duration::from_millis(5)).await;
            }
        });

        let failed = editor.auto_splitter.catalog.error.is_some();
        let selected = editor.auto_splitter_edit().selected_auto_splitter_path();
        assert_eq!(failed, path == &invalid);
        assert_eq!(selected.as_ref(), Some(&valid));
    }
}

#[test]
fn replacing_or_discarding_a_preview_keeps_its_commands_and_settings_private() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.wasm");
    let second = directory.path().join("second.wasm");
    for path in [&first, &second] {
        fs::write(path, START_TIMER_WASM).unwrap();
    }

    let (sink, timer) = sink();
    let original = timer
        .read()
        .unwrap()
        .run()
        .stored_auto_splitter_settings()
        .unwrap();
    let executor = Builder::new_current_thread().build().unwrap();
    let gate = PreparationGate::new();
    let prepare = |path: &Path, settings| {
        executor.block_on(prepare_local(
            path.to_owned(),
            sink.clone(),
            settings,
            gate.clone(),
        ))
    };
    for accept in [false, true] {
        let mut window = window();
        let mut edit = window.auto_splitter_edit();
        edit.preview_auto_splitter(prepare(&first, StoredAutoSplitterSettings::new()).unwrap());
        // The checkbox is published at the end of the same update that asks
        // to start. Seeing it proves the editor ran the module with a gated sink.
        let deadline = Instant::now() + Duration::from_secs(5);
        while edit.state.module.widgets().unwrap().is_empty() {
            assert!(
                Instant::now() < deadline,
                "preview did not publish its settings"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            timer.read().unwrap().current_phase(),
            TimerPhase::NotRunning
        );

        edit.apply_active_auto_splitter_setting_change("route", Value::String("  ".into()));
        // A partial path immediately hides the old widgets. Clearing it must
        // still retain the first module's latest map for reactivation.
        edit.select_auto_splitter(Path::new("partial"));
        assert!(edit.sync_auto_splitter_selected_path());
        edit.select_auto_splitter(Path::new(""));
        assert!(edit.sync_auto_splitter_selected_path());
        let retained = edit.settings_for_activation(Some(&first));
        assert_eq!(
            retained.settings_map().get("route"),
            Some(&Value::String("  ".into()))
        );
        edit.preview_auto_splitter(prepare(&first, retained).unwrap());
        assert_eq!(
            edit.stored_auto_splitter_settings_snapshot()
                .settings_map()
                .get("route"),
            Some(&Value::String("  ".into()))
        );

        let different = edit.settings_for_activation(Some(&second));
        assert!(different.settings_map().is_empty());
        let candidate = prepare(&second, different).unwrap();
        // store_settings uses the real command sink and fails admission while
        // gated, making this assertion independent of the worker's tick rate.
        candidate.runtime().store_settings();
        edit.preview_auto_splitter(candidate);
        edit.apply_active_auto_splitter_setting_change("route", Value::String("".into()));
        if !accept {
            drop(window);
            assert_eq!(
                timer
                    .read()
                    .unwrap()
                    .run()
                    .stored_auto_splitter_settings()
                    .unwrap(),
                original
            );
            continue;
        }

        let AcceptedAutoSplitter::Activate(candidate) = window.commit_auto_splitter() else {
            panic!("accepting the second module must transfer its gated runtime");
        };
        candidate.runtime().store_settings();
        assert_eq!(
            timer
                .read()
                .unwrap()
                .run()
                .stored_auto_splitter_settings()
                .unwrap(),
            original
        );
        let active = candidate.activate();
        active.store_settings();
        let stored = timer
            .read()
            .unwrap()
            .run()
            .stored_auto_splitter_settings()
            .unwrap();
        assert_eq!(stored.script_path().map(Path::new), Some(second.as_path()));
        assert_eq!(
            stored.settings_map().get("route"),
            Some(&Value::String("".into()))
        );
    }
}
