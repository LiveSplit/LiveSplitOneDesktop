//! Run-editor metadata, grouping and localization regression fixtures.
//!
//! Widgets receive test-owned preparation admission without opening native
//! windows. Language fixtures retain an instance-owned publisher and reader;
//! test constructors retain the same explicit runtime dependencies as production.

use crate::{
    integrations::auto_splitter_catalog::PreparationGate,
    localization::{self, Label, LiveLanguage, resolve},
    storage::{config::SharedConfig, images},
    ui::{
        auto_splitter_form::AutoSplitterSettingBinding,
        commands::{PromptDialogConfig, SplitsEditorWindowCommand},
        editor_controls::{EditorControls, sync_text_input},
        windows::{
            MessageDialogKind, TextPromptSubmit, WindowContent, WindowWidget,
            editors::splits::{
                SplitsEditorWindow, SplitsEditorWindowUiInputs,
                comparisons::{ComparisonHeaderMenuAction, ComparisonsMenuAction},
                controller::SplitsEditorFile,
                segments::{
                    EditorRowTarget, SegmentCellChrome, SegmentCommand,
                    selection::RunEditorStateExt,
                },
                shell::action::{IconTarget, SplitsEditorCommand, SplitsEditorTab},
            },
        },
    },
};
use livesplit_core::{
    Lang, Run, Segment, TimeSpan, auto_splitting,
    run::{editor::RowState as RunEditorRow, parser, saver},
    settings::Image as RunImage,
};
use livesplit_gui::{
    FontContext, PopupResult, PopupValue, WindowPresentation,
    graphics::{Rect, surfaces, text::FontMgr},
    input::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    theme::{self, Appearance, AppearanceHandle},
    widgets::{Event, TextInputChrome, TextInputHandle, ToggleHandle, Update, Widget},
};
use std::{env, fs, path::PathBuf, sync::Arc, time::Duration};

mod action_layout;
mod appearance;
mod chrome_focus;
mod draft_commit;
mod language;
mod metadata_edit;
#[cfg(target_os = "windows")]
mod pointer;
mod speedrun_com;

#[track_caller]
fn window() -> SplitsEditorWindow {
    window_with_language(&LiveLanguage::new(Lang::English))
}

// Interpreted edit commands edit through the portable engine; macOS edits text
// in the native view, so no such command reaches these fields there.
#[cfg(not(target_os = "macos"))]
#[test]
fn interpreted_metadata_edits_reach_the_run_and_undo_without_another_event() {
    use livesplit_gui::{
        accesskit::{Action, ActionRequest, TreeId},
        text_input::EditCommand,
    };

    let mut window = window();
    const GAME: &str = "fixture-game";
    window
        .metadata
        .game_name
        .with_field_mut(|field| field.input.set_text_and_reset_history(GAME.into()));
    window.apply_non_action_update(Update::none());
    window.configure_speedrun_com(true);
    window.editor.set_platform_name("fixture-platform");
    window.editor.set_region_name("fixture-region");
    window
        .editor
        .set_speedrun_com_variable("fixture-variable", "fixture-value");
    let site_metadata = window.editor.run().metadata().clone();
    let (tree, paths) = window
        .accessibility_tree("fixture", &FontContext::new(FontMgr::new()), 800.0, 700.0)
        .expect("the real editor lays out without a native window")
        .into_parts();
    let (id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.value() == Some(GAME) && node.supports_action(Action::Focus))
        .expect("the game input is exposed to accessibility");

    WindowWidget::handle_accessibility_action(
        &mut window,
        &paths[id],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );

    let menu = WindowPresentation::editing(&window).unwrap();

    for command in [EditCommand::SelectAll, EditCommand::DeleteSelection] {
        WindowWidget::handle_event(
            &mut window,
            Event::Edit {
                command,
                repeat: false,
                kill_buffer: &Default::default(),
                viewport: None,
            },
        );
    }

    assert_eq!(window.editor.run().game_name(), "");
    let deleted = WindowPresentation::editing(&window).unwrap();
    assert!(deleted.target.matches(&menu.target));
    assert!(deleted.availability.can_undo);

    WindowWidget::handle_event(
        &mut window,
        Event::Edit {
            command: EditCommand::Undo,
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        },
    );

    assert_eq!(window.editor.run().game_name(), GAME);
    assert_eq!(window.editor.run().metadata(), &site_metadata);

    assert!(
        WindowPresentation::editing(&window)
            .unwrap()
            .availability
            .can_redo
    );
}

#[test]
fn editor_menu_focus_tracks_segment_cells_and_excludes_the_icon() {
    let mut window = grouped_window();
    window.shell.root.clear_focus();
    assert!(window.shell.editor_panel.focus_first());
    assert!(WindowPresentation::editing(&window).is_none());
    assert!(window.shell.editor_panel.advance_focus_within(false));
    let name = WindowPresentation::editing(&window).unwrap();
    assert!(window.shell.editor_panel.advance_focus_within(false));
    let time = WindowPresentation::editing(&window).unwrap();
    assert!(!time.target.matches(&name.target));
    assert!(!name.target.is_live());
}

#[test]
fn file_drops_highlight_and_replace_only_the_icon_under_the_pointer() {
    use livesplit_gui::{FileDrop, accesskit::Role, graphics::Point};
    use std::cell::Cell;

    let mut editor = window();
    let fonts = FontContext::new(FontMgr::new());
    let directory = tempfile::tempdir().unwrap();
    let image = directory.path().join("Game Image.PNG");
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png"));
    fs::write(&image, bytes).unwrap();
    for (label, index) in [(Label::ChooseGameIconTitle, 0), (Label::SetSegmentIcon, 1)] {
        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts();
        let bounds = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Button && n.label() == Some(editor.resolve(label)))
            .nth(index)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let point = Point::new(
            (bounds.x0 + bounds.width() / 2.0) as f32,
            (bounds.y0 + bounds.height() / 2.0) as f32,
        );
        let icon = |w: &SplitsEditorWindow| {
            if index == 0 {
                *w.run().game_icon().id()
            } else {
                *w.run().segment(index).icon().id()
            }
        };
        let before = icon(&editor);
        for released in [false, true] {
            let target = Cell::new(None);
            let update = WindowWidget::handle_event(
                &mut editor,
                Event::FileDrop(FileDrop::new(point, &image, released, &target)),
            );
            assert!(target.get().is_some_and(|rect| rect.contains(point)));
            assert!(update.message.is_none());
            assert_eq!(before != icon(&editor), released);
            assert!(editor.run().segment(0).icon().is_empty());
        }
    }
    let previous = *editor.run().game_icon().id();
    fs::write(&image, b"not an image").unwrap();
    let failed = editor.handle_action(SplitsEditorCommand::DropIcon(IconTarget::Game, image));
    assert!(matches!(
        failed.message,
        Some(SplitsEditorWindowCommand::OpenMessageDialog { .. })
    ));
    assert_eq!(*editor.run().game_icon().id(), previous);
}

#[test]
fn icon_read_failure_returns_a_localized_dialog_without_mutating_or_replaying() {
    for &lang in localization::SUPPORTED_LANGUAGES {
        let mut editor = window_with_language(&LiveLanguage::new(lang));
        let mut before = String::new();
        saver::livesplit::save_run(editor.run(), &mut before).unwrap();
        let selected_before: Vec<_> = editor
            .editor_state()
            .segments()
            .filter(|segment| segment.selected.is_selected_or_active())
            .map(|segment| segment.segment_index)
            .collect();

        for target in [
            IconTarget::Game,
            IconTarget::Row(EditorRowTarget::Segment(1)),
        ] {
            // A path-only failure displays as exactly this text.
            let failure = images::ReadError::NotAFile {
                path: "fixture.icon: 診断".into(),
            };
            let update = editor.apply_icon_selection(target, Err(failure));
            assert!(update.needs_redraw);
            assert!(matches!(
                update.message,
                Some(SplitsEditorWindowCommand::OpenMessageDialog {
                    title,
                    description,
                    kind: MessageDialogKind::Error,
                }) if title == resolve(Label::FailedToOpenImageTitle, lang)
                    && description == "fixture.icon: 診断"
            ));

            let mut after = String::new();
            saver::livesplit::save_run(editor.run(), &mut after).unwrap();
            assert_eq!(after, before);
            let selected_after: Vec<_> = editor
                .editor_state()
                .segments()
                .filter(|segment| segment.selected.is_selected_or_active())
                .map(|segment| segment.segment_index)
                .collect();
            assert_eq!(selected_after, selected_before);
        }
    }
}

#[test]
fn add_comparison_result_returns_its_prompt_without_another_owner_event() {
    for &lang in localization::SUPPORTED_LANGUAGES {
        let mut editor = window_with_language(&LiveLanguage::new(lang));

        let result = PopupResult::new(
            editor.comparisons.comparisons_menu_source.clone(),
            PopupValue::Menu(ComparisonsMenuAction::Add.id()),
        );

        let update = WindowWidget::popup_result(&mut editor, &result);
        let Some(SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(config))) =
            update.message
        else {
            panic!("the popup result must return its prompt in this call");
        };

        assert!(update.needs_redraw);
        assert_eq!(config.title, resolve(Label::AddComparison, lang));
        assert!(matches!(config.submit, TextPromptSubmit::Add));
    }
}

#[test]
fn comparison_import_returns_error_or_prompt_without_a_handoff_slot() {
    for &lang in localization::SUPPORTED_LANGUAGES {
        let editor = window_with_language(&LiveLanguage::new(lang));
        let update = editor
            .comparisons
            .comparison_import_update(Err("fixture.read: 診断".into()), editor.language.get());
        assert!(update.needs_redraw);
        assert!(matches!(
            update.message,
            Some(SplitsEditorWindowCommand::OpenMessageDialog {
                title,
                description,
                kind: MessageDialogKind::Error,
            }) if title == resolve(Label::OpenSplitsFailedTitle, lang)
                && description == "fixture.read: 診断"
        ));
        let imported = editor.run().clone();

        let update = editor
            .comparisons
            .comparison_import_update(Ok((imported, "fixture.name".into())), editor.language.get());

        let Some(SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(config))) =
            update.message
        else {
            panic!("a successful import returns its naming prompt in the same call");
        };

        assert_eq!(config.title, resolve(Label::ImportComparison, lang));
        assert_eq!(config.default_value, "fixture.name");
        assert!(matches!(config.submit, TextPromptSubmit::Import { .. }));
    }
}

#[test]
fn comparison_import_rejects_empty_splits_before_asking_for_a_name() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("empty.lss");
    let mut xml = String::new();
    saver::livesplit::save_run(&Run::new(), &mut xml).unwrap();
    fs::write(&path, xml).unwrap();

    for &lang in localization::SUPPORTED_LANGUAGES {
        let mut editor = window_with_language(&LiveLanguage::new(lang));
        let before = editor.run().clone();
        let update = editor.finish_file_choice(SplitsEditorFile::ImportComparison, path.clone());
        assert!(matches!(
            update.message,
            Some(SplitsEditorWindowCommand::OpenMessageDialog {
                title,
                description,
                kind: MessageDialogKind::Error,
            }) if title == resolve(Label::OpenSplitsFailedTitle, lang)
                && description == resolve(Label::EmptySplitsError, lang)
        ));
        assert_eq!(editor.run(), &before);
    }
}

#[test]
fn comparison_import_retries_use_the_personal_best_from_the_selected_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Practice.wsplit");
    fs::write(&path, "Title=Practice\nFinish,0,15,10\n").unwrap();
    let mut editor = window();
    let update = editor.finish_file_choice(SplitsEditorFile::ImportComparison, path.clone());
    let Some(SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(config))) =
        update.message
    else {
        panic!("valid WSplit data opens the naming prompt");
    };
    assert_eq!(config.default_value, "Practice");
    fs::remove_file(path).unwrap();

    let taken = editor.run().custom_comparisons()[0].clone();
    assert!(
        editor
            .submit_text_prompt(config.submit.clone(), taken)
            .is_err()
    );
    editor
        .submit_text_prompt(config.submit, config.default_value)
        .unwrap();
    let last = editor.run().segments().last().unwrap();
    assert_eq!(
        last.comparison("Practice").real_time,
        Some(TimeSpan::from_seconds(15.0))
    );
}

#[test]
fn copy_menu_lists_the_current_draft_comparisons_in_run_order() {
    let mut editor = window();
    let source = "  Route β  ";
    let menu = PopupResult::new(
        editor.comparisons.comparisons_menu_source.clone(),
        PopupValue::Menu(ComparisonsMenuAction::Copy.id()),
    );

    for custom in [None, Some(source)] {
        if let Some(name) = custom {
            editor.editor.add_comparison(name).unwrap();
        }
        let update = editor.popup_result(&menu);
        let Some(SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::CopyComparison {
            comparisons,
        })) = update.message
        else {
            panic!("Copy must open the comparison selector");
        };
        assert!(
            comparisons
                .iter()
                .map(String::as_str)
                .eq(editor.run().comparisons())
        );
        assert_eq!(
            comparisons.iter().any(|name| name == source),
            custom.is_some()
        );
    }
}

#[test]
fn repeated_comparison_copies_preserve_existing_times_and_report_a_missing_source() {
    let source = "Route";
    for &lang in localization::SUPPORTED_LANGUAGES {
        let mut editor = window_with_language(&LiveLanguage::new(lang));
        editor.editor.add_comparison(source).unwrap();
        let first_time = Some(TimeSpan::from_seconds(12.0));
        let revised_time = Some(TimeSpan::from_seconds(10.0));
        editor
            .editor
            .active_segment()
            .set_comparison_time(source, first_time);
        editor.copy_comparison_name(source).unwrap();

        let first = format!("{source}{}", resolve(Label::CopySuffix, lang));
        let second = format!("{first} 2");
        editor
            .editor
            .active_segment()
            .set_comparison_time(source, revised_time);
        let result = PopupResult::new(
            editor.comparisons.comparison_header_menu_source.clone(),
            PopupValue::Menu(ComparisonHeaderMenuAction::Copy.id()),
        );
        editor
            .comparisons
            .comparison_header_menu_name
            .replace(Some(source.into()));
        let update = WindowWidget::popup_result(&mut editor, &result);
        assert!(update.needs_redraw && update.message.is_none());
        assert_eq!(
            editor.run().segment(0).comparison(&first).real_time,
            first_time
        );
        assert_eq!(
            editor.run().segment(0).comparison(&second).real_time,
            revised_time
        );

        // Copying the first copy must skip the occupied second name while
        // still taking its times from the comparison the user selected.
        editor.copy_comparison_name(&first).unwrap();
        assert_eq!(
            editor
                .run()
                .segment(0)
                .comparison(&format!("{first} 3"))
                .real_time,
            first_time
        );

        // A header menu captures its target when opened. A stale target
        // should receive the same error as a source removed since the dialog opened.
        editor
            .comparisons
            .comparison_header_menu_name
            .replace(Some("missing".into()));
        let update = WindowWidget::popup_result(&mut editor, &result);
        assert!(matches!(
            update.message,
            Some(SplitsEditorWindowCommand::OpenMessageDialog {
                title,
                description,
                kind: MessageDialogKind::Error,
            }) if title == resolve(Label::CopyComparison, lang)
                && description == resolve(Label::CopyComparisonError, lang)
        ));
    }
}

#[test]
fn manual_auto_splitter_path_becomes_due_once_at_its_deadline() {
    let mut editor = window();
    let path = PathBuf::from("fixture.first.wasm");

    sync_text_input(
        &editor.auto_splitter.auto_splitter_path,
        &path.to_string_lossy(),
    );

    assert!(
        editor
            .auto_splitter_edit()
            .sync_auto_splitter_selected_path()
    );

    let deadline = editor
        .auto_splitter
        .auto_splitter_path_edit_deadline
        .expect("a nonempty manual path has a debounce deadline");
    assert_eq!(editor.frame_request().deadline, Some(deadline));

    assert!(
        editor
            .auto_splitter_edit()
            .take_due_auto_splitter_path(deadline - Duration::from_nanos(1))
            .is_none()
    );

    assert_eq!(
        editor
            .auto_splitter_edit()
            .take_due_auto_splitter_path(deadline),
        Some(path)
    );

    assert!(
        editor
            .auto_splitter
            .auto_splitter_path_edit_deadline
            .is_none()
    );

    assert!(
        editor
            .auto_splitter_edit()
            .take_due_auto_splitter_path(deadline)
            .is_none()
    );
}

#[test]
fn clearing_or_applying_a_path_cancels_its_old_deferred_command() {
    let mut editor = window();

    sync_text_input(
        &editor.auto_splitter.auto_splitter_path,
        "fixture.first.wasm",
    );

    assert!(
        editor
            .auto_splitter_edit()
            .sync_auto_splitter_selected_path()
    );

    let old_deadline = editor
        .auto_splitter
        .auto_splitter_path_edit_deadline
        .expect("the first manual path is debounced");
    sync_text_input(&editor.auto_splitter.auto_splitter_path, "");
    let update = editor.apply_non_action_update(Update::none());
    assert!(update.needs_redraw && update.message.is_none());
    assert!(
        editor
            .auto_splitter_edit()
            .selected_auto_splitter_path()
            .is_none()
    );

    assert!(
        editor
            .auto_splitter_edit()
            .take_due_auto_splitter_path(old_deadline)
            .is_none()
    );

    sync_text_input(
        &editor.auto_splitter.auto_splitter_path,
        "fixture.second.wasm",
    );

    assert!(
        editor
            .auto_splitter_edit()
            .sync_auto_splitter_selected_path()
    );

    let old_deadline = editor
        .auto_splitter
        .auto_splitter_path_edit_deadline
        .expect("the replacement manual path is debounced");
    editor
        .auto_splitter_edit()
        .apply_live_auto_splitter_selection(Some(PathBuf::from("fixture.picked.wasm")));

    assert!(
        editor
            .auto_splitter
            .auto_splitter_path_edit_deadline
            .is_none()
    );

    assert!(
        editor
            .auto_splitter_edit()
            .take_due_auto_splitter_path(old_deadline)
            .is_none()
    );

    assert_eq!(
        editor.auto_splitter_edit().selected_auto_splitter_path(),
        Some(PathBuf::from("fixture.picked.wasm"))
    );
}

#[track_caller]
fn window_with_language(language: &LiveLanguage) -> SplitsEditorWindow {
    window_with_appearance(language, Appearance::Dark)
}

#[track_caller]
fn window_with_appearance(language: &LiveLanguage, appearance: Appearance) -> SplitsEditorWindow {
    // Snapshot fixtures keep their fixed input; real-reader behavior
    // is covered separately without publishing process-current preferences.
    window_with_appearance_reader(language, theme::LiveAppearance::new(appearance).reader())
}

#[track_caller]
fn window_with_appearance_reader(
    language: &LiveLanguage,
    appearance: AppearanceHandle,
) -> SplitsEditorWindow {
    let mut run = Run::new();

    for name in ["Start", "Subsplit A", "Subsplit B", "Finish"] {
        run.push_segment(Segment::new(name));
    }

    window_with_run_and_appearance_reader(run, language, appearance)
}

#[track_caller]
fn window_with_run_and_appearance_reader(
    run: Run,
    language: &LiveLanguage,
    appearance: AppearanceHandle,
) -> SplitsEditorWindow {
    window_with_controls(run, language, appearance, EditorControls::for_tests())
}

#[track_caller]
fn window_with_controls(
    run: Run,
    language: &LiveLanguage,
    appearance: AppearanceHandle,
    controls: EditorControls,
) -> SplitsEditorWindow {
    let mut window = SplitsEditorWindow::new(
        run.into(),
        Arc::new(auto_splitting::Runtime::new()),
        SharedConfig::default(),
        PreparationGate::new(),
        SplitsEditorWindowUiInputs {
            controls,
            language: language.reader(),
            appearance,
        },
    );

    // These fixtures isolate ordinary editor chrome without background services.
    // Speedrun.com-specific regressions enable the integration explicitly.
    window.configure_speedrun_com(false);
    window
}

#[test]
fn timing_tab_colors_capture_the_owner_without_replacing_focus_or_selection() {
    use crate::ui::editor_controls::tests::{assert_tab_paint, focus_tabs};
    use livesplit_gui::theme::LiveAppearance;
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut appearance = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance(&language, appearance.get());
    focus_tabs(&mut editor.shell.root, &editor.shell.timing_tabs, &fonts);
    editor.apply_non_action_update(Update::none());

    let captured = assert_tab_paint(
        &mut editor.shell.root,
        &editor.shell.timing_tabs,
        &fonts,
        Appearance::Dark,
    );

    appearance.set(Appearance::Light);
    editor.theme_changed();
    assert_eq!(editor.shell.timing_tabs.selected(), 1);

    assert_eq!(
        assert_tab_paint(
            &mut editor.shell.root,
            &editor.shell.timing_tabs,
            &fonts,
            Appearance::Dark
        ),
        captured
    );

    let mut fresh = window_with_appearance(&language, appearance.get());
    focus_tabs(&mut fresh.shell.root, &fresh.shell.timing_tabs, &fonts);
    fresh.apply_non_action_update(Update::none());

    let light = assert_tab_paint(
        &mut fresh.shell.root,
        &fresh.shell.timing_tabs,
        &fonts,
        Appearance::Light,
    );

    assert_eq!(captured.0, light.0);
    assert_ne!(captured.1, light.1);
    appearance.set(Appearance::Dark);
    fresh.theme_changed();
    assert_eq!(fresh.shell.timing_tabs.selected(), 1);

    assert_eq!(
        assert_tab_paint(
            &mut fresh.shell.root,
            &fresh.shell.timing_tabs,
            &fonts,
            Appearance::Light
        ),
        light
    );

    assert_eq!(
        assert_tab_paint(
            &mut editor.shell.root,
            &editor.shell.timing_tabs,
            &fonts,
            Appearance::Dark
        ),
        captured
    );
}

#[track_caller]
fn grouped_window() -> SplitsEditorWindow {
    let mut window = window();
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(1),
    ));
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegmentRange(2),
    ));
    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::CreateGroup));
    window
}

#[test]
fn language_changes_refresh_editor_chrome_without_losing_edits() {
    use crate::localization::{SUPPORTED_LANGUAGES, resolve};
    let mut language = LiveLanguage::new(Lang::English);
    let mut window = window_with_language(&language);
    window.shell.active_tab = SplitsEditorTab::AutoSplitter;
    window
        .shell
        .timing_tabs
        .set_selected(SplitsEditorTab::AutoSplitter.index(window.speedrun_com.enabled()));
    window.metadata.game_name.with_field_mut(|field| {
        field
            .input
            .set_text_and_reset_history("Uncommitted game".into())
    });
    window
        .auto_splitter
        .auto_splitter_path
        .with_field_mut(|field| {
            field
                .input
                .set_text_and_reset_history("my-module.wasm".into())
        });
    window
        .auto_splitter
        .auto_splitter_settings
        .active_runtime_path = Some(PathBuf::from("my-module.wasm"));
    window
        .auto_splitter
        .auto_splitter_settings
        .bindings
        .push(AutoSplitterSettingBinding::Bool {
            key: "custom".into(),
            description: "Module-provided setting".into(),
            tooltip: None,
            default_value: false,
            handle: ToggleHandle::new(false),
        });
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        language.set(lang);
        window.theme_changed();

        assert_eq!(
            window.shell.timing_tabs.items()[3],
            resolve(Label::AutoSplitter, lang)
        );

        assert_eq!(window.shell.timing_tabs.selected(), 3);
        assert_eq!(window.metadata.game_name.text(), "Uncommitted game");

        assert_eq!(
            window.auto_splitter.auto_splitter_path.text(),
            "my-module.wasm"
        );

        window
            .auto_splitter
            .auto_splitter_path
            .with_field_mut(|field| {
                assert_eq!(
                    field.data.placeholder,
                    resolve(Label::AutoSplitterPathPlaceholder, lang)
                );
            });
        let (tree, _) = window
            .accessibility_tree("editor", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(resolve(Label::ResetToDefaults, lang)))
        );
    }
}

#[track_caller]
fn draft(handle: &TextInputHandle<SegmentCellChrome>, value: &str) {
    handle.with_field_mut(|field| {
        field.input.set_text_and_reset_history(value.to_owned());
        // Model the widget's blur callback, which queues rather than commits.
        field.data.on_blur(&mut field.input);
    });
}

#[test]
fn group_creation_movement_removal_and_save_round_trip() {
    let mut window = grouped_window();
    assert_eq!(window.editor.run().segment_groups().groups()[0].start(), 1);
    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(
        0,
    )));
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::MoveSegmentsUp,
    ));
    assert_eq!(window.editor.run().segment_groups().groups()[0].start(), 0);
    assert_eq!(window.editor.run().segment(0).name(), "Subsplit A");
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::MoveSegmentsDown,
    ));
    assert_eq!(window.editor.run().segment_groups().groups()[0].start(), 1);
    draft(&window.segments.group_names[0], "Chapter");
    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(
        0,
    )));
    let mut xml = String::new();
    saver::livesplit::save_run(window.editor.run(), &mut xml).unwrap();
    let restored = parser::livesplit::parse(&xml).unwrap();

    assert_eq!(
        restored.segment_groups().groups()[0].name(),
        Some("Chapter")
    );

    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::RemoveGroup));
    assert!(window.editor.run().segment_groups().groups().is_empty());
    assert_eq!(window.editor.run().len(), 4);
}

#[test]
fn group_name_can_return_to_inherited_name() {
    let mut window = grouped_window();
    assert_eq!(window.segments.group_names[0].text(), "");

    assert_eq!(
        window.segments.group_names[0].with_field_mut(|f| f.data.placeholder.clone()),
        "Subsplit B"
    );

    draft(&window.segments.group_names[0], "Custom");
    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(
        0,
    )));
    draft(&window.segments.group_names[0], "");
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(3),
    ));

    assert_eq!(
        window.editor.run().segment_groups().groups()[0].name(),
        None
    );

    assert_eq!(window.editor.run().segment(0).name(), "Start");
}

#[test]
fn edits_commit_to_their_owner_before_segment_and_group_selection() {
    let actions = [
        SplitsEditorCommand::Segments(SegmentCommand::SelectSegment(3)),
        SplitsEditorCommand::Segments(SegmentCommand::SelectSegment(1)),
        SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(0)),
        SplitsEditorCommand::Segments(SegmentCommand::SelectGroupRange(0)),
        SplitsEditorCommand::Segments(SegmentCommand::ToggleGroup(0)),
    ];

    for action in actions {
        let mut window = grouped_window();
        window.handle_action(SplitsEditorCommand::Segments(
            SegmentCommand::SelectSegment(1),
        ));
        draft(&window.segments.segment_rows[1].split_time, "12.5");
        window.handle_action(action);

        assert_eq!(
            window
                .editor
                .run()
                .segment(1)
                .personal_best_split_time()
                .real_time,
            Some(TimeSpan::from_seconds(12.5))
        );

        assert_eq!(
            window
                .editor
                .run()
                .segment(0)
                .personal_best_split_time()
                .real_time,
            None
        );

        assert_eq!(
            window
                .editor
                .run()
                .segment(3)
                .personal_best_split_time()
                .real_time,
            None
        );
    }
}

#[test]
fn explicit_commit_applies_a_split_draft_without_a_blur() {
    let mut window = grouped_window();
    window.segments.segment_rows[1]
        .split_time
        .with_field_mut(|field| {
            field.input.set_text_and_reset_history("15".to_owned());
        });
    window.segments_edit().commit_segment_drafts();

    assert_eq!(
        window
            .editor
            .run()
            .segment(1)
            .personal_best_split_time()
            .real_time,
        Some(TimeSpan::from_seconds(15.0))
    );
}

#[test]
fn committing_a_preserved_focus_does_not_collapse_modifier_selection() {
    let mut window = grouped_window();
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(0),
    ));
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegmentAdditionally(3),
    ));
    draft(&window.segments.segment_rows[0].name, "Edited Start");
    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::ToggleGroup(
        0,
    )));

    assert!(
        window
            .editor_state()
            .segments()
            .all(|segment| segment.selected.is_selected_or_active())
    );

    window.handle_action(SplitsEditorCommand::Segments(SegmentCommand::ToggleGroup(
        0,
    )));
    let state = window.editor_state();

    assert_eq!(
        state
            .segments()
            .filter(|s| s.selected.is_selected_or_active())
            .map(|s| s.segment_index)
            .collect::<Vec<_>>(),
        vec![0, 3]
    );

    assert_eq!(window.editor.run().segment(0).name(), "Edited Start");
}

#[test]
fn clearing_group_icon_restores_inheritance_without_touching_segment_icon() {
    let mut window = grouped_window();

    let icon = RunImage::new(
        include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png"))
            .as_slice()
            .into(),
        RunImage::ICON,
    );

    window.editor.select_only(2);
    window.editor.active_segment().set_icon(icon.clone());
    window.editor.set_segment_group_icon(0, icon).unwrap();
    window.remove_segment_icon(EditorRowTarget::Group(0));
    let state = window.editor_state();
    let group = state
        .rows
        .iter()
        .find_map(|row| match row {
            RunEditorRow::SegmentGroup(group) => Some(group),
            _ => None,
        })
        .unwrap();
    let segment = state.segments().find(|s| s.segment_index == 2).unwrap();
    assert!(!group.has_explicit_icon);
    assert_eq!(group.icon, segment.icon);
}

#[test]
fn grouped_editor_renders_header_rows_and_controls() {
    let mut window = grouped_window();
    let fonts = FontContext::new(FontMgr::new());
    let size = Rect::from_xywh(0.0, 0.0, 1000.0, 650.0);
    window.shell.root.measure(&fonts, size.width()).unwrap();
    window.shell.root.layout(&fonts, size).unwrap();
    let mut surface = surfaces::raster_n32_premul((1000, 650)).unwrap();
    window
        .shell
        .root
        .draw(surface.canvas(), &fonts, false)
        .unwrap();
    assert_eq!(window.editor_state().rows.len(), 5);

    // Optional artifact for visual QA; ordinary test runs stay in memory.
    if let Some(path) = env::var_os("LSO_TEST_RENDER_PATH") {
        let png = surface.image_snapshot().encode_png().unwrap();
        fs::write(path, &png).unwrap();
    }
}

#[test]
fn focusing_the_active_segment_of_a_range_removes_only_that_segment() {
    let mut window = window();
    for command in [
        SegmentCommand::SelectSegment(2),
        SegmentCommand::SelectSegmentRange(0),
    ] {
        window.handle_action(SplitsEditorCommand::Segments(command));
    }

    assert!(window.shell.editor_panel.focus_first());
    window.apply_non_action_update(Update::none());
    assert!(
        !window
            .segments
            .selected_segment
            .is_target_selected(EditorRowTarget::Segment(1))
    );
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::RemoveSegments,
    ));
    assert_eq!(
        window
            .run()
            .segments()
            .iter()
            .map(Segment::name)
            .collect::<Vec<_>>(),
        ["Subsplit A", "Subsplit B", "Finish"]
    );
}

#[test]
fn accessibility_focus_selects_the_segment_that_receives_focus() {
    use livesplit_gui::accesskit::{Action, ActionRequest, Role, TreeId};

    let mut window = grouped_window();
    let (tree, paths) = window
        .accessibility_tree("fixture", &FontContext::new(FontMgr::new()), 1000.0, 700.0)
        .unwrap()
        .into_parts();
    let (id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TextInput && node.value() == Some("Finish"))
        .unwrap();
    window.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );

    let state = window.editor_state();
    for segment in state.segments() {
        assert_eq!(
            segment.selected.is_selected_or_active(),
            segment.name == "Finish"
        );
        assert_eq!(
            window
                .segments
                .selected_segment
                .selection_state(segment.segment_index),
            segment.selected
        );
    }
}

#[test]
fn tabbing_into_a_group_header_commits_the_previous_cell_and_selects_the_group() {
    let mut window = grouped_window();
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(0),
    ));
    assert!(window.shell.editor_panel.focus_first());

    // The icon menu now precedes the name and three time fields. The next
    // target is the group icon/name, whose canonical index is unrelated to row 1.
    for _ in 0..4 {
        assert!(window.shell.editor_panel.advance_focus_within(false));
    }

    window.segments.segment_rows[0]
        .best_segment_time
        .with_field_mut(|field| {
            field.input.set_text_and_reset_history("9".into());
        });
    assert!(window.shell.editor_panel.advance_focus_within(false));
    window.apply_non_action_update(Update::none());

    assert_eq!(
        window.editor.run().segment(0).best_segment_time().real_time,
        Some(TimeSpan::from_seconds(9.0))
    );

    let state = window.editor_state();

    assert_eq!(
        state
            .segments()
            .filter(|s| s.selected.is_selected_or_active())
            .map(|s| s.segment_index)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
}

#[test]
fn arrow_navigation_from_a_segment_icon_selects_the_next_semantic_row() {
    let mut window = grouped_window();
    window.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(0),
    ));
    assert!(window.shell.editor_panel.focus_first());

    // Focus starts on the icon, which must participate in the same retained
    // column identities as text fields instead of trapping vertical movement.
    let event = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(NamedKey::ArrowDown),
        key_without_modifiers: Key::Named(NamedKey::ArrowDown),
        text: None,
        text_with_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
    };

    let update = window
        .shell
        .editor_panel
        .handle_event(Event::KeyboardInput(&event));
    let action = update
        .message
        .expect("moving from the first icon selects the following group row");
    assert!(matches!(
        action.command,
        SplitsEditorCommand::Segments(SegmentCommand::SelectGroup(_))
    ));
    window.handle_action(action.command);
    let state = window.editor_state();

    assert_eq!(
        state
            .segments()
            .filter(|segment| segment.selected.is_selected_or_active())
            .map(|segment| segment.segment_index)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
}

#[test]
fn file_requests_describe_their_chooser_and_purpose_without_changing_the_run() {
    for &lang in localization::SUPPORTED_LANGUAGES {
        let editor = window_with_language(&LiveLanguage::new(lang));

        for (update, title, row) in [
            (editor.choose_game_icon(), Label::ChooseGameIconTitle, None),
            (
                editor.choose_segment_icon(EditorRowTarget::Segment(0)),
                Label::ChooseSegmentIconTitle,
                Some(EditorRowTarget::Segment(0)),
            ),
        ] {
            // Asking changes nothing until the application has the answer.
            assert!(!update.needs_redraw);
            let Some(SplitsEditorWindowCommand::ChooseFile(chooser, requested)) = update.message
            else {
                panic!("an icon request asks the application for a chooser");
            };
            assert_eq!(chooser.title, resolve(title, lang));
            match requested {
                SplitsEditorFile::GameIcon => assert!(row.is_none()),
                SplitsEditorFile::SegmentIcon(target) => assert!(row == Some(target)),
                _ => panic!("an icon request is for that icon"),
            }
        }
    }
}

#[test]
fn chosen_files_continue_their_purpose() {
    let mut editor = window();
    let path = PathBuf::from("fixture.chosen.wasm");

    // A chosen module is a complete path, so it applies without the typing
    // debounce.
    let update = editor.finish_file_choice(SplitsEditorFile::AutoSplitter, path.clone());
    assert!(update.needs_redraw && update.message.is_none());
    assert_eq!(
        editor
            .auto_splitter_edit()
            .selected_auto_splitter_path()
            .as_ref(),
        Some(&path)
    );
    assert!(
        editor
            .auto_splitter
            .auto_splitter_path_edit_deadline
            .is_none()
    );

    // The setting may be gone once the chooser answers.
    let update = editor.finish_file_choice(
        SplitsEditorFile::AutoSplitterSetting("fixture.missing".to_owned()),
        path,
    );
    assert!(!update.needs_redraw && update.message.is_none());

    let directory = tempfile::tempdir().unwrap();
    let update = editor.finish_file_choice(
        SplitsEditorFile::GameIcon,
        directory.path().join("missing.png"),
    );
    assert!(matches!(
        update.message,
        Some(SplitsEditorWindowCommand::OpenMessageDialog {
            title,
            kind: MessageDialogKind::Error,
            ..
        }) if title == resolve(Label::FailedToOpenImageTitle, Lang::English)
    ));

    let splits = directory.path().join("imported.lss");
    let mut bytes = String::new();
    saver::livesplit::save_run(editor.run(), &mut bytes).unwrap();
    fs::write(&splits, bytes).unwrap();
    let update = editor.finish_file_choice(SplitsEditorFile::ImportComparison, splits);
    let Some(SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(config))) =
        update.message
    else {
        panic!("readable splits ask for the imported comparison's name");
    };
    assert_eq!(config.default_value, "imported");
}
