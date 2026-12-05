//! Windowless coverage of typed requests crossing application ownership boundaries.
//!
//! Real window content supplies accessibility actions; the application consumes
//! their results after the content borrow ends. Fixtures avoid persistence, native
//! windows and the timer command sink, while retaining logical ownership cleanup.

use crate::{
    app::{
        LiveSplitOne,
        tests::support::{EDITOR_HEIGHT, WIDTH, activate, windowless::application},
    },
    layout::shared::SharedLayout,
    localization::{Label, get_locale_opt, resolve},
    storage::config::{Config, appearance::ThemePreference},
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand, SettingsWindowCommand},
        windows::{
            ABOUT_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, LayoutEditorWindow, MessageDialogKind,
            SETTINGS_WINDOW_KEY,
        },
    },
};
use livesplit_core::{Lang, Layout, Run, Segment, Timer};
use livesplit_gui::{
    Application, FontContext,
    accesskit::{Action, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
    input::{KeyEvent, NamedKey},
    widgets::{Event, Update},
};

#[track_caller]
fn next_settings_choice(app: &mut LiveSplitOne, fonts: &FontContext, old: &str) {
    let (tree, paths) = app
        .windows
        .get_mut(SETTINGS_WINDOW_KEY)
        .expect("the test opened Settings")
        .accessibility_tree("fixture", fonts, WIDTH, EDITOR_HEIGHT)
        .expect("the real Settings controls lay out without a native surface")
        .into_parts();
    let dropdown = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::ComboBox && node.value() == Some(old))
        .expect("the setting exposes its current choice")
        .0;
    assert!(livesplit_gui::dispatch_accessibility_action(
        app,
        SETTINGS_WINDOW_KEY,
        &paths[&dropdown],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: dropdown,
            data: None,
        },
    ));
    assert!(livesplit_gui::dispatch_window_event(
        app,
        SETTINGS_WINDOW_KEY,
        Event::KeyboardInput(&KeyEvent::press_for_tests(NamedKey::ArrowDown))
    ));
}

#[test]
fn settings_cancel_restores_preferences_and_removes_owned_dialogs() {
    let fonts = FontContext::new(FontMgr::new());
    // Explicit selections distinguish the two dropdowns by accessible value;
    // this fixture must not depend on their tree order or an English UI.
    let initial_language = Lang::French;
    let config = Config::with_ui_preferences(Some(initial_language), ThemePreference::Dark);
    let mut app = application(config);
    let saved_language = get_locale_opt(app.config.read(Config::selected_language));
    let saved_theme = app.config.read(Config::selected_theme);
    app.apply_update(Update::with_message(MainWindowCommand::OpenWindow(
        AuxiliaryWindow::Settings,
    )));

    next_settings_choice(&mut app, &fonts, initial_language.name());

    next_settings_choice(
        &mut app,
        &fonts,
        resolve(Label::ThemeDarkMode, Lang::German),
    );

    assert_eq!(
        get_locale_opt(app.ui_state.selected_language),
        get_locale_opt(Some(Lang::German))
    );

    assert_eq!(app.ui_state.selected_theme, ThemePreference::Light);

    app.apply_update(Update::with_message(
        SettingsWindowCommand::OpenMessageDialog {
            title: "fixture.title".into(),
            description: "fixture.description".into(),
            kind: MessageDialogKind::Error,
        },
    ));
    let dialog = app
        .windows
        .newest_dialog_of(SETTINGS_WINDOW_KEY)
        .expect("Settings owns the dialog it asked for");

    // Owner cancellation also handles a live child. It must finish routing before
    // removing either content object, then restore the persisted preference input.
    activate(&mut app, &fonts, SETTINGS_WINDOW_KEY, Label::Cancel);
    assert!(!app.windows.contains(SETTINGS_WINDOW_KEY));
    assert!(!app.windows.contains(dialog));
    assert!(app.windows.ownership().is_empty());

    assert_eq!(
        get_locale_opt(app.ui_state.selected_language),
        saved_language
    );

    assert_eq!(app.ui_state.selected_theme, saved_theme);

    assert_eq!(
        get_locale_opt(app.config.read(Config::selected_language)),
        saved_language
    );

    assert_eq!(app.config.read(Config::selected_theme), saved_theme);

    // A later native close acknowledgement must not restore preferences again.
    app.set_ui_preferences(Some(Lang::German), ThemePreference::Light);
    app.on_window_closed(SETTINGS_WINDOW_KEY);

    assert_eq!(
        get_locale_opt(app.ui_state.selected_language),
        get_locale_opt(Some(Lang::German))
    );

    assert_eq!(app.ui_state.selected_theme, ThemePreference::Light);
}

#[test]
fn layout_footer_routes_commit_and_discard_to_the_shared_session() {
    let fonts = FontContext::new(FontMgr::new());

    for apply in [false, true] {
        let mut app = application(Config::default());
        let language = app.ui_state.effective_language();

        app.shared_layout = SharedLayout::new(
            Layout::default_layout(language),
            app.config.read(Config::main_window_size),
        );

        let original_count = app.shared_layout.settings().components.len();
        let mut run = Run::new();
        run.push_segment(Segment::new("fixture.segment"));
        let timer = Timer::new(run)
            .expect("the timer fixture contains one valid segment")
            .into_shared();
        app.windows.set_layout_editor(LayoutEditorWindow::new(
            app.shared_layout.clone(),
            timer,
            Some(fonts.clone()),
            app.ui_state.language.reader(),
            app.ui_state.appearance.reader(),
            &app.controls,
        ));
        app.shared_layout
            .try_with_editor_mut(|editor| editor.duplicate_component())
            .expect("constructing the layout window opens its shared editor");
        app.shared_layout.mark_editor_modified();

        assert_eq!(
            app.shared_layout.settings().components.len(),
            original_count + 1
        );

        activate(
            &mut app,
            &fonts,
            LAYOUT_EDITOR_WINDOW_KEY,
            if apply { Label::Ok } else { Label::Cancel },
        );

        assert!(!app.windows.contains(LAYOUT_EDITOR_WINDOW_KEY));
        assert!(app.shared_layout.try_with_editor_mut(|_| ()).is_none());

        assert_eq!(
            app.shared_layout.settings().components.len(),
            original_count + usize::from(apply),
        );

        assert_eq!(app.shared_layout.is_modified(), apply);
    }
}

#[test]
fn about_close_keeps_other_auxiliary_content_open() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());

    for window in [AuxiliaryWindow::About, AuxiliaryWindow::Settings] {
        app.apply_update(Update::with_message(MainWindowCommand::OpenWindow(window)));
    }

    activate(&mut app, &fonts, ABOUT_WINDOW_KEY, Label::Ok);
    assert!(!app.windows.contains(ABOUT_WINDOW_KEY));
    assert!(app.windows.contains(SETTINGS_WINDOW_KEY));
}
