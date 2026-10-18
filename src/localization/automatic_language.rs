//! Instance-owned, lazy observation of the language used for Automatic selections.
//!
//! Composition supplies the one-shot detector; this module owns neither platform
//! queries nor UI preferences. Clones share one immutable result on the UI thread.
//! Explicit selections must not force observation, so opening an explicitly
//! localized application retains the same deferred detection boundary.

use std::{cell::LazyCell, rc::Rc};

use livesplit_core::Lang;

type LanguageDetector = Box<dyn FnOnce() -> Lang>;

/// Read-only automatic-language input shared by one application's consumers.
/// The detector runs at most once and is released after initialization. Cached
/// resolution and cloning allocate nothing and never invoke a dynamic callback.
#[derive(Clone)]
pub(crate) struct AutomaticLanguage(Rc<LazyCell<Lang, LanguageDetector>>);

impl AutomaticLanguage {
    /// Supply a non-reentrant detector that does not resolve this same provider.
    /// Production observation belongs to the platform adapter and runs on the UI
    /// thread; detector panics retain LazyCell's poisoning contract.
    pub(crate) fn new(detect: impl FnOnce() -> Lang + 'static) -> Self {
        Self(Rc::new(LazyCell::new(Box::new(detect))))
    }

    /// Resolve a selection without changing its Automatic/explicit identity.
    pub(crate) fn resolve(&self, selected: Option<Lang>) -> Lang {
        selected.unwrap_or_else(|| *LazyCell::force(&self.0))
    }
}

/// Preserve the locale parser and the missing-observation English default.
/// Unknown locale handling belongs to core's parser, without extra normalization.
pub(crate) fn language_from_locale(locale: Option<&str>) -> Lang {
    locale.map(Lang::parse_locale).unwrap_or(Lang::English)
}

#[cfg(test)]
mod tests {
    //! Injected observation counts and locale projections without OS/global state.

    use super::*;
    use crate::localization::{SUPPORTED_LANGUAGES, locale};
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
        assert_eq!(
            locale(language_from_locale(Some("unknown-locale"))),
            locale(Lang::English)
        );
    }
}
