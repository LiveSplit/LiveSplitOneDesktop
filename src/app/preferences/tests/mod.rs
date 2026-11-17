//! Application-owned preference projections and runtime dependency delivery.
//!
//! Fixtures build only in-memory application storage and dialog widgets: no config
//! load/save, clipboard, event loop or native window. Tests change the instance's
//! selection directly so unrelated language/paint globals are never mutated.

use crate::{
    app::preferences::*,
    config::SharedConfig,
    shared_layout::SharedLayout,
    timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    windows::{
        FIRST_DIALOG_WINDOW_KEY_RAW, MAIN_WINDOW_KEY, MessageDialogKind, MessageDialogWindow,
        SplitsEditorWindowUiInputs,
    },
};
use livesplit_core::Layout;
use livesplit_gui::{Application, PopupCommandQueue, RichClipboard, WindowKey};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

mod appearance;
mod automatic_language;
mod command_workflows;
mod dialog_appearance;
mod dialog_language;
mod editor_appearance;
mod settings_persistence;
mod window_commands;

fn application(config: Config) -> LiveSplitOne {
    let ui_state = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let shared_layout = SharedLayout::new(Layout::default(), config.main_window_size());
    let shared_config = SharedConfig::default();
    shared_config.update(|stored| *stored = config);
    LiveSplitOne {
        menu_bar: Default::default(),
        background: None,
        speedrun_com: crate::speedrun_com::Service::default(),
        config: shared_config,
        ui_state,
        shared_layout,
        hotkey_blocker: MainWindowCommandBlocker::default(),
        pending_main_window_commands: PendingMainWindowCommandQueue::default(),
        window_owner: HashMap::new(),
        owned_windows: HashMap::new(),
        main_window: None,
        splits_editor: None,
        layout_editor: None,
        settings_window: None,
        about_window: None,
        dialogs: HashMap::new(),
        modal_hosts: HashMap::new(),
        file_choice: None,
        workflow_dialogs: HashSet::new(),
        pending_quit: None,
        pending_documents: Default::default(),
        sum_of_best_cleaning: None,
        global_redraw_requested: false,
        next_dialog_key: FIRST_DIALOG_WINDOW_KEY_RAW,
        fonts: None,
        popups: PopupCommandQueue::new().producer(),
    }
}

fn add_dialog(app: &mut LiveSplitOne) -> WindowKey {
    let key = WindowKey::new(app.next_dialog_key);
    app.next_dialog_key += 1;

    let dialog = MessageDialogWindow::message(
        key,
        MAIN_WINDOW_KEY,
        String::new(),
        String::new(),
        MessageDialogKind::Info,
        app.ui_state.language.reader(),
        app.ui_state.appearance.reader(),
    );

    app.dialogs.insert(key, Box::new(dialog));
    key
}

#[test]
fn runtime_font_delivery_is_instance_owned_and_survives_the_supplied_handle() {
    let mut first = application(Config::default());
    let second = application(Config::default());
    assert!(first.fonts.is_none());
    assert!(second.fonts.is_none());

    // The empty manager is a deliberate injected dependency, not a request to
    // discover host fonts. Delivery must retain it without a global fallback.
    let supplied = livesplit_gui::FontContext::new(livesplit_gui::graphics::text::FontMgr::empty());
    first.on_fonts_ready(&supplied);
    drop(supplied);
    let retained = first
        .fonts
        .as_ref()
        .expect("font delivery retains the supplied manager in this application");
    assert_eq!(retained.manager().family_names().count(), 0);
    assert!(second.fonts.is_none());
}

#[test]
fn text_follows_the_previewed_and_restored_ui_language() {
    let mut app = application(Config::default());
    let fonts = livesplit_gui::FontContext::new(livesplit_gui::graphics::text::FontMgr::empty());
    app.on_fonts_ready(&fonts);
    assert_eq!(&*fonts.locale(), "en");

    app.preview_ui_preferences(Some(Lang::Japanese), ThemePreference::Light);
    assert_eq!(&*fonts.locale(), "ja");

    // A theme change alone keeps every paragraph cache valid.
    let generation = fonts.locale_generation();
    app.preview_ui_preferences(Some(Lang::Japanese), ThemePreference::Dark);
    assert_eq!(fonts.locale_generation(), generation);

    app.restore_ui_preferences_from_config();
    assert_eq!(&*fonts.locale(), "en");
}

fn native_themes(app: &LiveSplitOne) -> Vec<(WindowKey, Option<WindowTheme>)> {
    app.windows()
        .into_iter()
        .map(|definition| (definition.key, definition.theme))
        .collect()
}

#[test]
fn native_definitions_follow_preview_and_restore_for_existing_and_new_dialogs() {
    let config: Config = serde_saphyr::from_str("general:\n  theme: dark\n")
        .expect("the in-memory fixture contains a valid persisted dark theme");
    let mut app = application(config);
    let existing = add_dialog(&mut app);
    assert_eq!(native_themes(&app), [(existing, Some(WindowTheme::Dark))]);

    app.ui_state.set_preferences(None, ThemePreference::Light);
    assert_eq!(native_themes(&app), [(existing, Some(WindowTheme::Light))]);
    let opened_during_preview = add_dialog(&mut app);

    assert_eq!(
        native_themes(&app),
        [
            (existing, Some(WindowTheme::Light)),
            (opened_during_preview, Some(WindowTheme::Light)),
        ]
    );

    app.config
        .read(|config| app.ui_state.restore_from_config(config));
    let opened_after_restore = add_dialog(&mut app);

    assert_eq!(
        native_themes(&app),
        [
            (existing, Some(WindowTheme::Dark)),
            (opened_during_preview, Some(WindowTheme::Dark)),
            (opened_after_restore, Some(WindowTheme::Dark)),
        ]
    );
}

#[test]
fn native_automatic_theme_follows_os_instead_of_resolved_paint_appearance() {
    let mut app = application(Config::default());
    let dialog = add_dialog(&mut app);

    for (preference, expected) in [
        (ThemePreference::Automatic, None),
        (ThemePreference::Dark, Some(WindowTheme::Dark)),
        (ThemePreference::Light, Some(WindowTheme::Light)),
    ] {
        app.ui_state.set_preferences(None, preference);

        for system_theme in [None, Some(WindowTheme::Dark), Some(WindowTheme::Light)] {
            app.ui_state.sync_system_theme(system_theme);
            assert_eq!(native_themes(&app), [(dialog, expected)]);
        }
    }
}

#[test]
fn native_theme_selection_is_isolated_between_application_instances() {
    let mut first = application(Config::default());
    let mut second = application(Config::default());
    let first_dialog = add_dialog(&mut first);
    let second_dialog = add_dialog(&mut second);
    first.ui_state.set_preferences(None, ThemePreference::Dark);
    second
        .ui_state
        .set_preferences(None, ThemePreference::Light);
    assert_eq!(
        native_themes(&first),
        [(first_dialog, Some(WindowTheme::Dark))]
    );

    assert_eq!(
        native_themes(&second),
        [(second_dialog, Some(WindowTheme::Light))]
    );

    first
        .ui_state
        .set_preferences(None, ThemePreference::Automatic);
    assert_eq!(native_themes(&first), [(first_dialog, None)]);

    assert_eq!(
        native_themes(&second),
        [(second_dialog, Some(WindowTheme::Light))]
    );
}

#[test]
fn menu_labels_follow_all_language_previews_and_restore_for_existing_and_new_readers() {
    use crate::localization::{Label, SUPPORTED_LANGUAGES, resolve};

    let config = Config::default();

    let mut state = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let existing_reader = state.text_input_menu_labels.clone();
    let original = existing_reader.snapshot();

    for &lang in SUPPORTED_LANGUAGES {
        state.set_preferences(Some(lang), ThemePreference::Dark);
        let expected = text_input_context_menu_labels(lang);
        let labels = existing_reader.snapshot();
        assert_eq!(&*labels, &expected);
        assert_eq!(&*state.text_input_menu_labels.clone().snapshot(), &expected);
        assert_eq!(labels.cut, resolve(Label::Cut, lang));
        assert_eq!(labels.copy, resolve(Label::Copy, lang));
        assert_eq!(labels.paste, resolve(Label::Paste, lang));
        assert_eq!(labels.delete, resolve(Label::Delete, lang));
        assert_eq!(labels.select_all, resolve(Label::SelectAll, lang));

        state.restore_from_config(&config);
        assert_eq!(&*existing_reader.snapshot(), &*original);

        assert_eq!(
            &*state.text_input_menu_labels.snapshot(),
            &text_input_context_menu_labels(state.automatic_language.resolve(None))
        );
    }
}

#[test]
fn menu_labels_are_instance_owned_and_reused_for_theme_only_changes() {
    let config = Config::default();

    let mut first = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let mut second = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let second_original = second.text_input_menu_labels.snapshot();
    first.set_preferences(Some(Lang::German), ThemePreference::Dark);
    let first_preview = first.text_input_menu_labels.snapshot();

    assert_eq!(
        &*first_preview,
        &text_input_context_menu_labels(Lang::German)
    );

    assert_eq!(
        &*second.text_input_menu_labels.snapshot(),
        &*second_original
    );

    first.set_preferences(Some(Lang::German), ThemePreference::Light);
    first.sync_system_theme(Some(WindowTheme::Light));
    assert!(Rc::ptr_eq(
        &first_preview,
        &first.text_input_menu_labels.snapshot()
    ));
    second.set_preferences(Some(Lang::Japanese), ThemePreference::Automatic);

    assert_eq!(
        &*second.text_input_menu_labels.snapshot(),
        &text_input_context_menu_labels(Lang::Japanese)
    );

    assert!(Rc::ptr_eq(
        &first_preview,
        &first.text_input_menu_labels.snapshot()
    ));
}

#[test]
fn prompt_language_follows_live_previews_and_restores_the_saved_selection() {
    use crate::localization::{Label, SUPPORTED_LANGUAGES, locale, resolve};

    let config: Config = serde_saphyr::from_str("general:\n  lang: de\n")
        .expect("the in-memory fixture contains a valid persisted language");

    let mut state = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    for &lang in SUPPORTED_LANGUAGES {
        state.set_preferences(Some(lang), ThemePreference::Dark);
        assert_eq!(locale(state.effective_language()), locale(lang));

        for label in [
            Label::AddVariable,
            Label::ApplyHotkeysFailedTitle,
            Label::SaveSplitsQuestionTitle,
            Label::SaveLayoutQuestionDescription,
            Label::UpdateTimesQuestionTitle,
            Label::CleanPrompt,
        ] {
            assert_eq!(state.resolve(label), resolve(label, lang));
        }

        state.restore_from_config(&config);
        assert_eq!(locale(state.effective_language()), locale(Lang::German));

        assert_eq!(
            state.resolve(Label::SaveSplitsQuestionTitle),
            resolve(Label::SaveSplitsQuestionTitle, Lang::German)
        );
    }
}

#[test]
fn prompt_language_is_instance_owned_and_automatic_does_not_change_saved_preferences() {
    use crate::localization::{Label, locale, resolve};

    let config: Config = serde_saphyr::from_str("general:\n  lang: ja\n")
        .expect("the in-memory fixture contains a valid persisted language");

    let mut first = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let second = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    first.set_preferences(Some(Lang::German), ThemePreference::Dark);
    assert_eq!(locale(first.effective_language()), locale(Lang::German));
    assert_eq!(locale(second.effective_language()), locale(Lang::Japanese));

    first.set_preferences(None, ThemePreference::Light);
    // Test builds fix the automatic locale to English; resolving Automatic must
    // neither borrow another instance's preview nor overwrite the saved choice.
    assert!(first.selected_language.is_none());
    assert_eq!(locale(first.effective_language()), locale(Lang::English));

    assert_eq!(
        first.resolve(Label::CleanPrompt),
        resolve(Label::CleanPrompt, Lang::English)
    );

    assert_eq!(locale(second.effective_language()), locale(Lang::Japanese));

    assert_eq!(
        locale(
            config
                .selected_language()
                .expect("the fixture saves a language")
        ),
        locale(Lang::Japanese)
    );

    first.restore_from_config(&config);
    assert_eq!(locale(first.effective_language()), locale(Lang::Japanese));
}

fn run_with_cleaning_candidates() -> livesplit_core::Run {
    use livesplit_core::{Run, Segment, Time, TimeSpan};

    // Each recorded skipped split is faster than the combined best segments, so
    // skipping the first cleanup still leaves a second prompt to replay.
    const BEST_SEGMENT_SECONDS: f64 = 10.0;
    const CANDIDATE_ATTEMPTS: [(i32, f64); 2] = [(1, 5.0), (2, 6.0)];
    let mut run = Run::new();

    for name in ["A", "B"] {
        let mut segment = Segment::new(name);
        segment.set_best_segment_time(
            Time::new().with_real_time(Some(TimeSpan::from_seconds(BEST_SEGMENT_SECONDS))),
        );
        run.push_segment(segment);
    }

    for (attempt, seconds) in CANDIDATE_ATTEMPTS {
        run.segment_mut(0)
            .segment_history_mut()
            .insert(attempt, Time::new());

        run.segment_mut(1).segment_history_mut().insert(
            attempt,
            Time::new().with_real_time(Some(TimeSpan::from_seconds(seconds))),
        );
    }

    run
}

#[test]
fn cleaning_continuations_use_the_new_preview_for_descriptions_and_dialogs() {
    use crate::{
        localization::{Label, SUPPORTED_LANGUAGES, locale, resolve},
        windows::SPLITS_EDITOR_WINDOW_KEY,
    };

    use livesplit_core::run::editor::cleaning::SumOfBestCleaner;
    use livesplit_gui::{FontContext, graphics::text::FontMgr};

    let run = run_with_cleaning_candidates();
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(Config::default());
        open_editor(&mut app, run.clone());
        // The editor normalizes imported histories when it opens. Both the
        // application and this oracle must replay the accepted editor run.
        let editor_run = app
            .splits_editor
            .as_ref()
            .expect("the fixture opens a splits editor")
            .run()
            .clone();
        let initial = if locale(lang) == locale(Lang::German) {
            Lang::Japanese
        } else {
            Lang::German
        };

        app.ui_state
            .set_preferences(Some(initial), ThemePreference::Dark);
        app.advance_sum_of_best_cleaning(None);
        let first = WindowKey::new(app.next_dialog_key - 1);
        assert!(app.dialogs.contains_key(&first));

        app.ui_state
            .set_preferences(Some(lang), ThemePreference::Light);
        window_commands::activate(&mut app, &fonts, first, Label::No);
        assert!(!app.dialogs.contains_key(&first));
        assert_eq!(app.dialogs.len(), 1);
        let next = WindowKey::new(app.next_dialog_key - 1);
        // Ask the core directly for the second candidate, independently of the
        // application's workflow state. Skipping never applies the first token.
        let mut replay = editor_run.clone();
        let mut oracle = SumOfBestCleaner::new(&mut replay, lang);
        assert!(oracle.next_potential_clean_up().is_some());
        let expected = oracle
            .next_potential_clean_up()
            .expect("skipping the first candidate leaves another cleanup")
            .to_string();

        assert_eq!(
            app.sum_of_best_cleaning
                .as_ref()
                .map(|prompt| prompt.description()),
            Some(expected.as_str())
        );

        assert_eq!(app.window_owner.get(&next), Some(&SPLITS_EDITOR_WINDOW_KEY));
        let dialog = app
            .dialogs
            .get_mut(&next)
            .expect("the continuation opens a dialog");
        let title = resolve(Label::CleanPrompt, lang);
        assert_eq!(dialog.definition(None).title, title);
        let (tree, _) = dialog
            .accessibility_tree(title, &fonts, 420.0, 190.0)
            .expect("the in-memory dialog lays out using embedded fonts")
            .into_parts();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(expected.as_str()))
        );

        window_commands::activate(&mut app, &fonts, next, Label::Cancel);
        assert!(app.sum_of_best_cleaning.is_none());
        assert!(app.dialogs.is_empty());
        app.advance_sum_of_best_cleaning(None);
        let dismissed = WindowKey::new(app.next_dialog_key - 1);
        assert!(app.on_window_close_requested(dismissed));
        assert!(app.sum_of_best_cleaning.is_none());
        assert!(app.dialogs.is_empty());
        assert!(app.splits_editor.is_some());
    }
}

#[test]
fn cleaning_keeps_accepted_edits_when_later_skipped_cancelled_or_manually_closed() {
    use crate::{localization::Label, windows::SPLITS_EDITOR_WINDOW_KEY};
    use livesplit_core::run::editor::cleaning::SumOfBestCleaner;
    use livesplit_gui::{FontContext, graphics::text::FontMgr};

    let fonts = FontContext::new(FontMgr::new());

    for response in [Some(Label::No), Some(Label::Cancel), None] {
        let mut app = application(Config::default());
        app.ui_state
            .set_preferences(Some(Lang::Japanese), ThemePreference::Dark);
        open_editor(&mut app, run_with_cleaning_candidates());
        let mut expected = app.splits_editor.as_ref().unwrap().run().clone();
        let mut cleaner = SumOfBestCleaner::new(&mut expected, Lang::Japanese);
        let accepted = cleaner
            .next_potential_clean_up()
            .expect("the normalized editor fixture has a candidate")
            .into();
        cleaner.apply(accepted);

        app.advance_sum_of_best_cleaning(None);
        let first = WindowKey::new(app.next_dialog_key - 1);
        window_commands::activate(&mut app, &fonts, first, Label::Yes);
        assert!(!app.has_window(first));
        assert!(app.global_redraw_requested);
        assert!(app.sum_of_best_cleaning.is_some());
        assert_eq!(app.dialogs.len(), 1);
        let second = WindowKey::new(app.next_dialog_key - 1);

        assert_eq!(
            app.window_owner.get(&second),
            Some(&SPLITS_EDITOR_WINDOW_KEY)
        );

        app.global_redraw_requested = false;

        if let Some(response) = response {
            window_commands::activate(&mut app, &fonts, second, response);
        } else {
            assert!(app.on_window_close_requested(second));
        }

        assert!(app.dialogs.is_empty());
        assert!(app.sum_of_best_cleaning.is_none());
        assert!(!app.global_redraw_requested);
        let actual = app
            .splits_editor
            .as_ref()
            .expect("ending cleaning keeps the editor and its accepted edits")
            .run();

        // Compare actual editor history with a separate core-cleaner application;
        // dialog descriptions and opaque token identity are not an oracle.
        for attempt in [1, 2] {
            assert_eq!(
                actual.segment(1).segment_history().get(attempt),
                expected.segment(1).segment_history().get(attempt)
            );
        }
    }
}

#[test]
fn empty_cleaning_reports_localized_info_without_retaining_a_question_or_redrawing() {
    use crate::localization::{Label, SUPPORTED_LANGUAGES, resolve};
    use livesplit_core::{Run, Segment};
    use livesplit_gui::{FontContext, graphics::text::FontMgr};

    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut app = application(Config::default());
        app.ui_state
            .set_preferences(Some(lang), ThemePreference::Dark);
        let mut run = Run::new();
        run.push_segment(Segment::new("fixture.segment"));
        open_editor(&mut app, run);
        app.advance_sum_of_best_cleaning(None);
        assert!(app.sum_of_best_cleaning.is_none());
        assert!(!app.global_redraw_requested);
        assert_eq!(app.dialogs.len(), 1);
        let key = WindowKey::new(app.next_dialog_key - 1);
        let dialog = app.dialogs.get_mut(&key).unwrap();
        let title = resolve(Label::CleaningMenu, lang);
        assert_eq!(dialog.definition(None).title, title);
        let (tree, _) = dialog
            .accessibility_tree(title, &fonts, 420.0, 190.0)
            .expect("the info dialog lays out without a native window")
            .into_parts();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(resolve(Label::NothingToCleanUp, lang)))
        );

        window_commands::activate(&mut app, &fonts, key, Label::Ok);
        assert!(app.dialogs.is_empty());
        assert!(app.sum_of_best_cleaning.is_none());
        assert!(app.splits_editor.is_some());
    }
}

fn open_editor(app: &mut LiveSplitOne, run: livesplit_core::Run) {
    use crate::{auto_splitter_catalog::PreparationGate, windows::SplitsEditorWindow};
    use livesplit_core::{Timer, auto_splitting};
    use std::sync::Arc;

    let timer = Timer::new(run.clone())
        .expect("the editor fixture contains valid segments")
        .into_shared();
    app.splits_editor = Some(SplitsEditorWindow::new(
        run,
        None,
        Arc::new(auto_splitting::Runtime::new()),
        timer,
        app.config.clone(),
        PreparationGate::new(),
        SplitsEditorWindowUiInputs {
            clipboard: RichClipboard::default(),
            popups: PopupCommandQueue::new().producer(),
            language: app.ui_state.language.reader(),
            appearance: app.ui_state.appearance.reader(),
        },
    ));
}
