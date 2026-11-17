//! Windowless coverage of typed requests crossing application ownership boundaries.
//!
//! Real window content supplies accessibility actions; the application consumes
//! their results after the content borrow ends. Fixtures avoid persistence, native
//! windows and the timer command sink, while retaining logical ownership cleanup.

use crate::{
    app::preferences::tests::*,
    localization::{Label, get_locale_opt, resolve},
    window_commands::{
        AboutWindowCommand, AuxiliaryWindow, MainWindowCommand, SettingsWindowCommand,
    },
    windows::{
        ABOUT_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, LayoutEditorWindow, SETTINGS_WINDOW_KEY,
    },
};
use livesplit_core::{Run, Segment, Timer};
use livesplit_gui::{
    FontContext,
    accesskit::{Action, ActionData, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
    widgets::Update,
};

// The common logical test bounds fit each real footer without a native surface.
const WIDTH: f32 = 520.0;
const HEIGHT: f32 = 700.0;

pub fn activate(app: &mut LiveSplitOne, fonts: &FontContext, key: WindowKey, label: Label) {
    let language = app.ui_state.effective_language();
    let (tree, paths) = app
        .window_mut(key)
        .expect("the test opened the requested window")
        .accessibility_tree("fixture", fonts, WIDTH, HEIGHT)
        .expect("the real window lays out without a native surface")
        .into_parts();
    let button = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(label, language))
        })
        .expect("the window contains the localized footer action")
        .0;
    assert!(livesplit_gui::dispatch_accessibility_action(
        app,
        key,
        &paths[&button],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: button,
            data: None,
        },
    ));
}

fn set_settings_value(app: &mut LiveSplitOne, fonts: &FontContext, old: &str, new: &str) {
    let (tree, paths) = app
        .window_mut(SETTINGS_WINDOW_KEY)
        .expect("the test opened Settings")
        .accessibility_tree("fixture", fonts, WIDTH, HEIGHT)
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
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: dropdown,
            data: Some(ActionData::Value(new.into())),
        },
    ));
}

#[test]
fn settings_cancel_restores_preferences_and_removes_owned_dialogs() {
    let fonts = FontContext::new(FontMgr::new());
    // Explicit selections distinguish the two dropdowns by accessible value;
    // this fixture must not depend on their tree order or an English UI.
    let initial_language = Lang::Japanese;
    let config = serde_saphyr::from_str(&format!(
        "general:\n  lang: {}\n  theme: dark\n",
        localization::locale(initial_language),
    ))
    .expect("the fixture contains valid persisted preference values");
    let mut app = application(config);
    let saved_language = get_locale_opt(app.config.read(Config::selected_language));
    let saved_theme = app.config.read(Config::selected_theme);
    app.apply_update(Update::with_message(MainWindowCommand::OpenWindow(
        AuxiliaryWindow::Settings,
    )));

    set_settings_value(
        &mut app,
        &fonts,
        initial_language.name(),
        Lang::German.name(),
    );

    set_settings_value(
        &mut app,
        &fonts,
        resolve(Label::ThemeDarkMode, Lang::German),
        resolve(Label::ThemeLightMode, Lang::German),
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
    let dialog = WindowKey::new(app.next_dialog_key - 1);
    assert_eq!(app.window_owner.get(&dialog), Some(&SETTINGS_WINDOW_KEY));

    // Owner cancellation also handles a live child. It must finish routing before
    // removing either content object, then restore the persisted preference input.
    activate(&mut app, &fonts, SETTINGS_WINDOW_KEY, Label::Cancel);
    assert!(!app.has_window(SETTINGS_WINDOW_KEY));
    assert!(!app.has_window(dialog));
    assert!(app.window_owner.is_empty());
    assert!(app.owned_windows.is_empty());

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
    app.preview_ui_preferences(Some(Lang::German), ThemePreference::Light);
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
        app.layout_editor = Some(LayoutEditorWindow::new(
            app.shared_layout.clone(),
            timer,
            Some(fonts.clone()),
            app.ui_state.language.reader(),
            app.ui_state.appearance.reader(),
            &app.popups,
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

        assert!(!app.has_window(LAYOUT_EDITOR_WINDOW_KEY));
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
    assert!(!app.has_window(ABOUT_WINDOW_KEY));
    assert!(app.has_window(SETTINGS_WINDOW_KEY));
}

#[test]
fn about_link_error_is_owned_by_about_and_closes_with_it() {
    let mut app = application(Config::default());
    app.apply_update(Update::with_message(MainWindowCommand::OpenWindow(
        AuxiliaryWindow::About,
    )));
    app.apply_update(Update::with_message(
        AboutWindowCommand::OpenMessageDialog {
            title: resolve(
                Label::OpenBrowserFailedTitle,
                app.ui_state.effective_language(),
            )
            .to_owned(),
            description: "fixture.browser.failure".into(),
            kind: MessageDialogKind::Error,
        },
    ));
    assert!(app.has_window(ABOUT_WINDOW_KEY));
    assert_eq!(app.dialogs.len(), 1);
    let dialog = *app.dialogs.keys().next().unwrap();
    assert_eq!(app.window_owner.get(&dialog), Some(&ABOUT_WINDOW_KEY));

    app.apply_update(Update::with_message(AboutWindowCommand::Close));
    assert!(!app.has_window(ABOUT_WINDOW_KEY));
    assert!(app.dialogs.is_empty() && app.window_owner.is_empty());
}
