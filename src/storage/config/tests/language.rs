//! Exercise default runs and layouts with an explicit language and instance-local preferences.

use crate::{
    localization::{Label, SUPPORTED_LANGUAGES, locale, resolve},
    storage::{config::*, documents::default_run},
};
use livesplit_core::Layout;

fn config_with_other_language(lang: Lang) -> Config {
    // A deliberately different saved selection detects accidental ambient
    // or configuration lookups in operations that require a resolved input.
    let saved = if locale(lang) == locale(Lang::German) {
        Lang::Japanese
    } else {
        Lang::German
    };
    Config::with_ui_preferences(Some(saved), ThemePreference::Automatic)
}

#[test]
fn default_run_uses_explicit_language_and_requires_save_as() {
    for &lang in SUPPORTED_LANGUAGES {
        let mut config = config_with_other_language(lang);
        let run = config.parse_run_or_default(lang);

        assert_eq!(run.len(), 1);
        assert_eq!(run.segment(0).name(), resolve(Label::Time, lang));
        assert!(config.direct_splits_save_path().is_none());
    }
}

#[test]
fn default_layout_uses_explicit_language_without_changing_saved_selection() -> serde_json::Result<()>
{
    for &lang in SUPPORTED_LANGUAGES {
        let mut config = config_with_other_language(lang);
        let saved_selection = config.settings.language.clone();
        let timer = Timer::new(default_run(lang))
            .expect("the default fixture contains a valid single-segment run");
        let layout = config.parse_layout_or_default(&timer, lang);
        let mut actual = Vec::new();
        layout.settings().write_json(&mut actual)?;
        let mut expected = Vec::new();
        Layout::default_layout(lang)
            .settings()
            .write_json(&mut expected)?;

        assert_eq!(actual, expected);
        assert_eq!(config.settings.language, saved_selection);
    }

    Ok(())
}
