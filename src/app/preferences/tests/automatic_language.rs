//! Application-owned Automatic observation through preview and restoration.
//!
//! Fixtures inject detectors and in-memory configuration without publishing paint
//! or language globals. Cache sharing must not collapse optional preference identity
//! or allow one application to borrow another application's observed language.

use crate::{
    app::preferences::tests::*,
    localization::{AutomaticLanguage, SUPPORTED_LANGUAGES, get_locale_opt, locale},
};
use std::{cell::Cell, rc::Rc};

#[test]
fn automatic_previews_restore_through_the_originating_application_cache() {
    for &detected in SUPPORTED_LANGUAGES {
        let observations = Rc::new(Cell::new(0));
        let observed = observations.clone();
        let automatic = AutomaticLanguage::new(move || {
            observed.set(observed.get() + 1);
            detected
        });
        let saved: Config = serde_saphyr::from_str("general:\n  lang: en\n")
            .expect("the fixture contains an explicit saved language");
        let mut state = AppUiState::from_config(&saved, automatic.clone());

        let mut independent = AppUiState::from_config(
            &Config::default(),
            AutomaticLanguage::new(|| Lang::Japanese),
        );

        let reader = state.language.reader();
        assert_eq!(observations.get(), 0);

        for &preview in SUPPORTED_LANGUAGES {
            state.set_preferences(Some(preview), ThemePreference::Dark);
            assert_eq!(locale(reader.get()), locale(preview));
        }

        assert_eq!(observations.get(), 0);
        state.set_preferences(None, ThemePreference::Light);
        assert!(state.selected_language.is_none());
        assert_eq!(locale(reader.get()), locale(detected));
        assert_eq!(observations.get(), 1);

        assert_eq!(
            &*state.text_input_menu_labels.snapshot(),
            &text_input_context_menu_labels(detected)
        );

        state.set_preferences(Some(detected), ThemePreference::Light);

        assert_eq!(
            get_locale_opt(state.selected_language),
            Some(locale(detected))
        );

        state.set_preferences(None, ThemePreference::Dark);
        assert!(state.selected_language.is_none());
        assert_eq!(observations.get(), 1);
        state.restore_from_config(&saved);
        assert_eq!(locale(reader.get()), locale(Lang::English));
        assert_eq!(get_locale_opt(state.selected_language), Some("en"));
        state.restore_from_config(&Config::default());
        assert!(state.selected_language.is_none());
        assert_eq!(locale(reader.get()), locale(detected));
        // A later consumer retains exactly this application's cached observation.
        let reopened = AppUiState::from_config(&Config::default(), automatic);
        assert_eq!(locale(reopened.effective_language()), locale(detected));
        assert_eq!(observations.get(), 1);
        independent.set_preferences(None, ThemePreference::Automatic);

        assert_eq!(
            locale(independent.effective_language()),
            locale(Lang::Japanese)
        );
    }
}
