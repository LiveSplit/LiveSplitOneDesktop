//! Instance-owned, lazy observation of the language used for Automatic selections,
//! and of the system locale that text is laid out for.
//!
//! Composition supplies the one-shot detector; this module owns neither platform
//! queries nor UI preferences. Clones share one immutable result on the UI thread.
//! Resolving an explicit selection's UI language never forces observation, so
//! opening an explicitly localized application keeps detection deferred until
//! text is first laid out (see [`AutomaticLanguage::text_locale`]).

use crate::localization::locale;
use livesplit_core::Lang;
use std::{borrow::Cow, cell::LazyCell, rc::Rc};

/// What the detector observed: the language Automatic resolves to and, when
/// known, the system locale it came from (a BCP 47 tag such as `ja-JP`).
struct Observation {
    language: Lang,
    locale: Option<Box<str>>,
}

type Detector = Box<dyn FnOnce() -> Observation>;

/// Read-only automatic-language input shared by one application's consumers.
/// The detector runs at most once and is released after initialization. Cached
/// resolution and cloning allocate nothing and never invoke a dynamic callback.
#[derive(Clone)]
pub struct AutomaticLanguage(Rc<LazyCell<Observation, Detector>>);

impl AutomaticLanguage {
    /// Supply a non-reentrant detector of the language alone, which does not
    /// resolve this same provider; text is then laid out for that language's
    /// tag. Detector panics retain LazyCell's poisoning contract. Tests inject
    /// languages this way; the application observes the system locale.
    #[cfg(test)]
    pub fn new(detect: impl FnOnce() -> Lang + 'static) -> Self {
        Self(Rc::new(LazyCell::new(Box::new(move || Observation {
            language: detect(),
            locale: None,
        }))))
    }

    /// Observe the system locale once, as a BCP 47 tag (the platform adapter
    /// normalizes POSIX names). Automatic uses the language parsed from it, and
    /// text keeps its region where it applies. The observer runs on the UI thread.
    pub fn from_system_locale(observe: impl FnOnce() -> Option<String> + 'static) -> Self {
        Self(Rc::new(LazyCell::new(Box::new(move || {
            let observed = observe();
            Observation {
                language: language_from_locale(observed.as_deref()),
                locale: observed
                    .filter(|observed| is_language_tag(observed))
                    .map(String::into_boxed_str),
            }
        }))))
    }

    /// Resolve a selection without changing its Automatic/explicit identity.
    pub fn resolve(&self, selected: Option<Lang>) -> Lang {
        selected.unwrap_or_else(|| LazyCell::force(&self.0).language)
    }

    /// The locale text is laid out for under `selected`: the UI language, as
    /// precisely as it is known (see [`text_locale`]). Unlike [`Self::resolve`],
    /// this observes the system locale for an explicit selection as well.
    pub fn text_locale(&self, selected: Option<Lang>) -> Cow<'static, str> {
        let observation = LazyCell::force(&self.0);
        text_locale(
            selected,
            observation.language,
            observation.locale.as_deref(),
        )
    }
}

/// The locale for laying out text, as a BCP 47 tag. Font fallback and Han
/// glyph forms follow it, so it is the UI language, with as much detail as the
/// system locale adds:
///
/// - Automatic uses the whole system locale (`ja-JP`, `zh-HK`), even for a
///   language the UI does not offer, whose text is still the user's.
/// - An explicit choice uses the system locale when that is the same UI
///   language, which keeps a region the language's own tag lacks: Traditional
///   Chinese on a Hong Kong system stays `zh-HK`, whose forms differ from
///   Taiwan's. Otherwise it is the language's tag (`ja`, `zh-Hant`).
///
/// Without a usable system locale, both use the language's tag.
fn text_locale(selected: Option<Lang>, automatic: Lang, system: Option<&str>) -> Cow<'static, str> {
    let language = selected.unwrap_or(automatic);

    match system {
        Some(system) if selected.is_none() || same_language(system, language) => {
            Cow::Owned(system.to_owned())
        }
        _ => Cow::Borrowed(locale(language)),
    }
}

/// Whether the system locale `system` is the UI language `language`. Core's
/// parser maps an unknown language to English, so the primary language subtags
/// must agree as well (Swedish is not English).
fn same_language(system: &str, language: Lang) -> bool {
    let tag = locale(language);
    primary_subtag(system).eq_ignore_ascii_case(primary_subtag(tag))
        && locale(Lang::parse_locale(system)) == tag
}

fn primary_subtag(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

/// Whether `observed` starts with a BCP 47 language subtag. POSIX's `C` and
/// `POSIX` locales name no language, and text is then laid out for the UI
/// language's tag instead.
fn is_language_tag(observed: &str) -> bool {
    let language = primary_subtag(observed);
    (2..=3).contains(&language.len()) && language.bytes().all(|byte| byte.is_ascii_alphabetic())
}

/// Preserve the locale parser and the missing-observation English default.
/// Unknown locale handling belongs to core's parser, without extra normalization.
fn language_from_locale(locale: Option<&str>) -> Lang {
    locale.map(Lang::parse_locale).unwrap_or(Lang::English)
}

#[cfg(test)]
mod tests {
    //! Injected observation counts and locale projections without OS/global state.

    use crate::localization::{SUPPORTED_LANGUAGES, automatic_language::*, locale};
    use std::cell::Cell;

    #[test]
    fn explicit_choices_skip_detection_and_clones_share_one_lazy_result() {
        let observations = Rc::new(Cell::new(0));
        let observed = observations.clone();
        let automatic = AutomaticLanguage::new(move || {
            observed.set(observed.get() + 1);
            Lang::German
        });
        let retained = automatic.clone();

        for &selected in SUPPORTED_LANGUAGES {
            assert_eq!(locale(automatic.resolve(Some(selected))), locale(selected));
        }

        assert_eq!(observations.get(), 0);
        assert_eq!(locale(retained.resolve(None)), locale(Lang::German));
        assert_eq!(observations.get(), 1);
        drop(automatic);

        for &selected in SUPPORTED_LANGUAGES {
            assert_eq!(locale(retained.resolve(Some(selected))), locale(selected));
            assert_eq!(locale(retained.resolve(None)), locale(Lang::German));
        }

        assert_eq!(observations.get(), 1);
    }

    #[test]
    fn independently_owned_detectors_keep_different_automatic_languages() {
        for &lang in SUPPORTED_LANGUAGES {
            let first = AutomaticLanguage::new(move || lang);
            let second = AutomaticLanguage::new(|| Lang::Japanese);
            assert_eq!(locale(first.resolve(None)), locale(lang));
            assert_eq!(locale(second.resolve(None)), locale(Lang::Japanese));
        }
    }

    #[test]
    fn locale_projection_preserves_parser_aliases_and_missing_or_unknown_fallback() {
        for &lang in SUPPORTED_LANGUAGES {
            assert_eq!(
                locale(language_from_locale(Some(locale(lang)))),
                locale(lang)
            );
        }

        for observed in ["de-DE", "en_US", "pt-BR", "zh-Hant", "unknown-locale", ""] {
            assert_eq!(
                locale(language_from_locale(Some(observed))),
                locale(Lang::parse_locale(observed))
            );
        }

        assert_eq!(locale(language_from_locale(None)), locale(Lang::English));

        // Automatic follows the system's script, not private-use subtags.
        assert_eq!(
            locale(language_from_locale(Some("zh-Hant-TW-x-hans"))),
            locale(Lang::ChineseTraditional)
        );

        assert_eq!(
            locale(language_from_locale(Some("unknown-locale"))),
            locale(Lang::English)
        );
    }

    #[test]
    fn text_is_laid_out_for_the_ui_language_with_the_system_locale_s_detail() {
        use Lang::*;

        for (selected, automatic, system, expected) in [
            // Automatic takes the whole system locale, even for a language the
            // UI does not offer.
            (None, Japanese, Some("ja-JP"), "ja-JP"),
            (None, ChineseTraditional, Some("zh-HK"), "zh-HK"),
            (None, English, Some("sv-SE"), "sv-SE"),
            (None, English, None, "en"),
            // An explicit choice keeps the system locale's region only when it
            // is the same UI language, including the Chinese script.
            (Some(ChineseTraditional), English, Some("zh-HK"), "zh-HK"),
            (Some(ChineseTraditional), English, Some("zh-CN"), "zh-Hant"),
            (Some(ChineseSimplified), English, Some("zh-TW"), "zh-Hans"),
            // The script subtag decides over the region: Simplified Chinese
            // for Hong Kong is Simplified, and keeps its region only then.
            (
                Some(ChineseSimplified),
                English,
                Some("zh-Hans-HK"),
                "zh-Hans-HK",
            ),
            (
                Some(ChineseTraditional),
                English,
                Some("zh-Hans-HK"),
                "zh-Hant",
            ),
            (None, ChineseSimplified, Some("zh-Hans-HK"), "zh-Hans-HK"),
            // Private use names no script: this system reads Traditional.
            (
                Some(ChineseTraditional),
                English,
                Some("zh-Hant-TW-x-hans"),
                "zh-Hant-TW-x-hans",
            ),
            (
                Some(ChineseSimplified),
                English,
                Some("zh-Hant-TW-x-hans"),
                "zh-Hans",
            ),
            (Some(English), English, Some("en-GB"), "en-GB"),
            (Some(English), English, Some("sv-SE"), "en"),
            (Some(Japanese), English, Some("en-US"), "ja"),
            (Some(Portuguese), English, Some("pt-BR"), "pt"),
            (Some(BrazilianPortuguese), English, Some("pt-BR"), "pt-BR"),
            (Some(Korean), English, None, "ko"),
        ] {
            assert_eq!(
                text_locale(selected, automatic, system),
                expected,
                "{:?} on {system:?}",
                selected.map(locale)
            );
        }
    }

    #[test]
    fn locales_without_a_language_fall_back_to_the_ui_language_s_tag() {
        for observed in ["C", "POSIX", ""] {
            let automatic =
                AutomaticLanguage::from_system_locale(move || Some(observed.to_owned()));
            assert_eq!(automatic.text_locale(None), "en");
            assert_eq!(automatic.text_locale(Some(Lang::Japanese)), "ja");
        }
    }

    #[test]
    fn only_laying_out_text_observes_the_system_for_explicit_choices() {
        let observations = Rc::new(Cell::new(0));
        let observed = observations.clone();
        let automatic = AutomaticLanguage::from_system_locale(move || {
            observed.set(observed.get() + 1);
            Some("zh-HK".to_owned())
        });

        assert_eq!(locale(automatic.resolve(Some(Lang::Japanese))), "ja");
        assert_eq!(observations.get(), 0);
        assert_eq!(
            automatic.text_locale(Some(Lang::ChineseTraditional)),
            "zh-HK"
        );
        assert_eq!(automatic.text_locale(None), "zh-HK");
        assert_eq!(locale(automatic.resolve(None)), "zh-Hant");
        assert_eq!(observations.get(), 1);
    }
}
