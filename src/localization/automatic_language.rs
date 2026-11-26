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

    /// Observe preferred BCP 47 tags once on the UI thread. Use the first
    /// translated language and keep the full tag for regional text layout.
    pub fn from_system_locales<I: IntoIterator<Item = String>>(
        observe: impl FnOnce() -> I + 'static,
    ) -> Self {
        Self(Rc::new(LazyCell::new(Box::new(move || {
            let mut first = None;
            for tag in observe().into_iter().filter(|tag| is_language_tag(tag)) {
                if let Some(language) = supported_language(&tag) {
                    return Observation {
                        language,
                        locale: Some(tag.into_boxed_str()),
                    };
                }
                if first.is_none() {
                    first = Some(tag.into_boxed_str());
                }
            }
            // Even when the UI falls back to English, the first real language
            // tag still guides font fallback for names and other user text.
            Observation {
                language: Lang::English,
                locale: first,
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
        Some(system)
            if selected.is_none()
                || supported_language(system).map(locale) == Some(locale(language)) =>
        {
            Cow::Owned(system.to_owned())
        }
        _ => Cow::Borrowed(locale(language)),
    }
}

/// Core resolves regions and scripts, but also returns English for unknown
/// languages. Only a matching primary subtag represents an offered translation.
fn supported_language(tag: &str) -> Option<Lang> {
    let language = Lang::parse_locale(tag);
    primary_subtag(tag)
        .eq_ignore_ascii_case(primary_subtag(locale(language)))
        .then_some(language)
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
        let language_from_locale = |tag: Option<&'static str>| {
            AutomaticLanguage::from_system_locales(move || tag.map(str::to_owned)).resolve(None)
        };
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
    fn automatic_respects_preference_order_and_keeps_the_chosen_regional_tag() {
        for (preferences, language, tag) in [
            (&["de-DE", "en-US"][..], "de", "de-DE"),
            (&["sv-SE", "de-AT", "en-US"], "de", "de-AT"),
            (&["en-GB", "de-DE"], "en", "en-GB"),
            (&["sv-SE", "zh-HK"], "zh-Hant", "zh-HK"),
            (&["C", "sv-SE", "fi-FI"], "en", "sv-SE"),
            (&[], "en", "en"),
        ] {
            let automatic = AutomaticLanguage::from_system_locales(move || {
                preferences.iter().map(|tag| (*tag).to_owned())
            });
            assert_eq!(locale(automatic.resolve(None)), language);
            assert_eq!(automatic.text_locale(None), tag);
            assert_eq!(locale(automatic.resolve(Some(Lang::French))), "fr");
        }
    }

    #[test]
    fn locales_without_a_language_fall_back_to_the_ui_language_s_tag() {
        for observed in ["C", "POSIX", ""] {
            let automatic =
                AutomaticLanguage::from_system_locales(move || Some(observed.to_owned()));
            assert_eq!(automatic.text_locale(None), "en");
            assert_eq!(automatic.text_locale(Some(Lang::Japanese)), "ja");
        }
    }

    #[test]
    fn only_laying_out_text_observes_the_system_for_explicit_choices() {
        let observations = Rc::new(Cell::new(0));
        let observed = observations.clone();
        let automatic = AutomaticLanguage::from_system_locales(move || {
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
