//! Derived paint publication from in-memory preferences and system observations.
//!
//! Tests do not publish process-current appearance or create windows. Native-theme
//! projections have separate coverage; these assertions concern resolved paint,
//! restoration, independent readers and unchanged redraw admission under overrides.

use crate::app::preferences::tests::*;
use livesplit_gui::{
    graphics::Color,
    theme::{Appearance, CaretWidth, Contrast, ContrastColors, Motion, TextScale},
};

#[test]
fn text_scale_survives_previews_and_leaves_the_authored_timer_layout_intact() {
    let mut app = application(Config::default());
    let retained = app.ui_state.appearance.reader();
    let layout = serde_json::to_string(&app.shared_layout.settings()).unwrap();
    let large = TextScale::new(2.25).unwrap();
    app.on_text_scale_changed(large);
    assert!(app.take_global_redraw_request());
    app.on_text_scale_changed(large);
    assert!(!app.take_global_redraw_request());
    app.set_ui_preferences(None, ThemePreference::Light);
    assert_eq!(retained.get().text_scale(), large);
    app.restore_ui_preferences_from_config();
    assert_eq!(retained.get().text_scale(), large);
    app.on_text_scale_changed(TextScale::DEFAULT);
    assert_eq!(retained.get().text_scale(), TextScale::DEFAULT);
    assert_eq!(
        serde_json::to_string(&app.shared_layout.settings()).unwrap(),
        layout
    );
}

#[test]
fn caret_width_survives_theme_previews_without_persisting_or_crossing_owners() {
    let mut app = application(Config::default());
    let other = application(Config::default());
    let retained = app.ui_state.appearance.reader();
    let saved = app
        .config
        .read(|config| serde_json::to_string(config).unwrap());
    let layout = serde_json::to_string(&app.shared_layout.settings()).unwrap();
    let width = CaretWidth::new(8).unwrap();
    app.on_caret_width_changed(width);
    assert!(app.take_global_redraw_request());
    app.on_caret_width_changed(width);
    assert!(!app.take_global_redraw_request());

    for theme in [ThemePreference::Light, ThemePreference::Dark] {
        app.set_ui_preferences(None, theme);
        app.sync_system_theme(Some(WindowTheme::Light));
        assert_eq!(retained.get().text_input_style(18.0).caret_width, 8.0);

        assert_eq!(
            other
                .ui_state
                .appearance
                .get()
                .text_input_style(18.0)
                .caret_width,
            1.0
        );
    }

    app.restore_ui_preferences_from_config();
    assert_eq!(retained.get().text_input_style(18.0).caret_width, 8.0);

    assert_eq!(
        app.config
            .read(|config| serde_json::to_string(config).unwrap()),
        saved
    );

    assert_eq!(
        serde_json::to_string(&app.shared_layout.settings()).unwrap(),
        layout
    );
}

#[test]
fn increased_contrast_keeps_explicit_theme_previews_and_saved_restoration() {
    let mut app = application(Config::default());
    let retained = app.ui_state.appearance.reader();
    app.on_contrast_changed(Contrast::Increased);
    app.on_motion_changed(Motion::Reduced);

    for (selection, expected) in [
        (ThemePreference::Light, Color::WHITE),
        (ThemePreference::Dark, Color::BLACK),
    ] {
        app.set_ui_preferences(None, selection);
        app.sync_system_theme(Some(WindowTheme::Light));
        assert_eq!(retained.get().panel_background_color(), expected);
        assert!(retained.get().toggle_style().animation_duration.is_zero());
        app.on_contrast_changed(Contrast::Standard);

        assert_eq!(
            retained.get(),
            selection
                .resolve(Some(WindowTheme::Light))
                .with_motion(Motion::Reduced)
        );

        app.on_contrast_changed(Contrast::Increased);
    }

    app.restore_ui_preferences_from_config();
    assert_eq!(retained.get().panel_background_color(), Color::WHITE);
    app.on_contrast_changed(Contrast::Standard);

    assert_eq!(
        retained.get(),
        Appearance::Light.with_motion(Motion::Reduced)
    );
}

#[test]
fn contrast_overrides_previews_but_never_persists_or_changes_the_timer_layout() {
    let saved: Config = Config::with_ui_preferences(None, ThemePreference::Light);
    let mut app = application(saved);
    let other = application(Config::default());
    let retained = app.ui_state.appearance.reader();
    let before = serde_json::to_string(&app.shared_layout.settings()).unwrap();

    let colors = ContrastColors {
        canvas: Color::BLACK,
        text: Color::WHITE,
        button: Color::BLACK,
        button_text: Color::YELLOW,
        highlight: Color::YELLOW,
        highlight_text: Color::BLACK,
        disabled_text: Color::GRAY,
        link: Color::CYAN,
    };

    let contrast = Contrast::Forced(colors);
    app.on_contrast_changed(contrast);
    assert!(app.take_global_redraw_request());
    app.on_contrast_changed(contrast);
    assert!(!app.take_global_redraw_request());

    for theme in [
        ThemePreference::Dark,
        ThemePreference::Light,
        ThemePreference::Automatic,
    ] {
        app.set_ui_preferences(None, theme);
        app.sync_system_theme(Some(WindowTheme::Dark));
        assert_eq!(retained.get().text_color(), colors.text);
        assert_eq!(retained.get().panel_background_color(), colors.canvas);
        assert!(!other.ui_state.appearance.get().has_high_contrast());
        app.restore_ui_preferences_from_config();
        app.on_contrast_changed(Contrast::Standard);
        assert_eq!(retained.get(), Appearance::Light);
        app.on_contrast_changed(contrast);
    }

    assert_eq!(
        app.config.read(Config::selected_theme),
        ThemePreference::Light
    );

    assert_eq!(
        serde_json::to_string(&app.shared_layout.settings()).unwrap(),
        before
    );
}

#[test]
fn motion_survives_theme_previews_and_restoration_without_crossing_owners() {
    let mut first = application(Config::default());
    let other = application(Config::default());
    let retained = first.ui_state.appearance.reader();
    let other = other.ui_state.appearance.reader();
    first.on_motion_changed(Motion::Reduced);
    assert!(first.take_global_redraw_request());
    assert!(retained.get().toggle_style().animation_duration.is_zero());
    assert!(!other.get().toggle_style().animation_duration.is_zero());
    first.on_motion_changed(Motion::Reduced);
    assert!(!first.take_global_redraw_request());

    for theme in [
        ThemePreference::Light,
        ThemePreference::Dark,
        ThemePreference::Automatic,
    ] {
        first.set_ui_preferences(None, theme);
        assert!(retained.get().toggle_style().animation_duration.is_zero());
        first.restore_ui_preferences_from_config();
        assert!(retained.get().toggle_style().animation_duration.is_zero());
    }

    first.on_motion_changed(Motion::Full);
    assert!(!retained.get().toggle_style().animation_duration.is_zero());
}

#[test]
fn appearance_readers_follow_previews_observations_and_saved_restoration() {
    for (theme, expected) in [
        (ThemePreference::Automatic, Appearance::Dark),
        (ThemePreference::Dark, Appearance::Dark),
        (ThemePreference::Light, Appearance::Light),
    ] {
        let initial: Config = Config::with_ui_preferences(None, theme);

        let state = AppUiState::from_config(
            &initial,
            localization::AutomaticLanguage::new(|| Lang::English),
        );

        assert_eq!(state.appearance.reader().get(), expected);
    }

    let saved: Config = Config::with_ui_preferences(None, ThemePreference::Dark);

    let mut state = AppUiState::from_config(
        &saved,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let retained = state.appearance.reader();
    assert_eq!(retained.get(), Appearance::Dark);

    for (observed, automatic) in [
        (None, Appearance::Dark),
        (Some(WindowTheme::Dark), Appearance::Dark),
        (Some(WindowTheme::Light), Appearance::Light),
    ] {
        state.sync_system_theme(observed);

        for (selection, expected) in [
            (ThemePreference::Automatic, automatic),
            (ThemePreference::Dark, Appearance::Dark),
            (ThemePreference::Light, Appearance::Light),
        ] {
            state.set_preferences(Some(Lang::German), selection);
            assert_eq!(state.selected_theme(), selection);
            assert_eq!(retained.get(), expected);
            assert_eq!(state.appearance.reader().get(), expected);

            assert_eq!(
                localization::locale(state.language.reader().get()),
                localization::locale(Lang::German)
            );

            state.restore_from_config(&saved);
            assert_eq!(state.selected_theme(), ThemePreference::Dark);
            assert_eq!(retained.get(), Appearance::Dark);
            assert_eq!(state.system_theme, observed);
        }
    }
}

#[test]
fn explicit_overrides_record_observations_without_redraw_or_cross_instance_publication() {
    let saved: Config = Config::with_ui_preferences(None, ThemePreference::Dark);
    let mut first = application(saved);
    let mut second = application(Config::default());
    let first_reader = first.ui_state.appearance.reader();
    let second_reader = second.ui_state.appearance.reader();
    second
        .ui_state
        .set_preferences(None, ThemePreference::Light);

    for observed in [
        Some(WindowTheme::Light),
        Some(WindowTheme::Dark),
        None,
        Some(WindowTheme::Light),
    ] {
        // The real application entry point must record the latest observation
        // without invoking refresh/global publication while an override is active.
        first.sync_system_theme(observed);
        assert!(!first.global_redraw_requested);
        assert_eq!(first.ui_state.system_theme, observed);
        assert_eq!(first_reader.get(), Appearance::Dark);
        assert_eq!(second_reader.get(), Appearance::Light);
    }

    first
        .ui_state
        .set_preferences(None, ThemePreference::Automatic);
    assert_eq!(first_reader.get(), Appearance::Light);
    assert!(!first.ui_state.sync_system_theme(Some(WindowTheme::Light)));
    assert!(first.ui_state.sync_system_theme(Some(WindowTheme::Dark)));
    assert_eq!(first_reader.get(), Appearance::Dark);
    assert_eq!(second_reader.get(), Appearance::Light);
    assert!(!first.global_redraw_requested);
}

#[test]
fn system_theme_callbacks_repaint_only_when_the_selected_palette_changes() {
    let mut app = application(Config::default());
    let retained = app.ui_state.appearance.reader();

    for (scheme, expected, repaint) in [
        (None, Appearance::Dark, false),
        (Some(WindowTheme::Light), Appearance::Light, true),
        (Some(WindowTheme::Dark), Appearance::Dark, true),
        (None, Appearance::Dark, false),
        (Some(WindowTheme::Light), Appearance::Light, true),
        (None, Appearance::Dark, true),
    ] {
        app.on_system_theme_changed(scheme);
        assert_eq!(retained.get(), expected);
        assert_eq!(app.take_global_redraw_request(), repaint);
    }

    for (selection, expected) in [
        (ThemePreference::Light, Appearance::Light),
        (ThemePreference::Dark, Appearance::Dark),
    ] {
        app.set_ui_preferences(None, selection);
        assert!(app.take_global_redraw_request());
        for scheme in [Some(WindowTheme::Dark), None, Some(WindowTheme::Light)] {
            app.on_system_theme_changed(scheme);
            assert_eq!(retained.get(), expected);
            assert!(!app.take_global_redraw_request());
        }
        app.set_ui_preferences(None, ThemePreference::Automatic);
        assert_eq!(retained.get(), Appearance::Light);
    }
}
