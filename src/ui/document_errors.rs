//! Localized presentation of document failures, independent of widgets.
//!
//! Storage owns the failure kinds and their technical causes. Callers supply
//! the language to show them in, which differs by caller: opens follow the
//! effective interface language, while replacing the timer's run follows the
//! saved language. This module neither selects a language nor performs I/O.

use crate::{
    localization::{Label, resolve},
    storage::documents::{Kind, OpenError},
};
use livesplit_core::Lang;
use std::borrow::Cow;

/// The title of the dialog reporting that a document of `kind` failed to open.
pub fn open_failed_title(kind: Kind) -> Label {
    match kind {
        Kind::Splits => Label::OpenSplitsFailedTitle,
        Kind::Layout => Label::OpenLayoutFailedTitle,
    }
}

/// Describe why a document could not be opened. The application's own
/// failures are localized, and technical causes are shown verbatim.
pub fn open_error_text(error: &OpenError, lang: Lang) -> Cow<'static, str> {
    match error {
        OpenError::EmptyRun => Cow::Borrowed(empty_run_text(lang)),
        OpenError::SavedAsDifferentType => {
            Cow::Borrowed(resolve(Label::FileSavedAsDifferentType, lang))
        }
        OpenError::Io(_) | OpenError::Encoding(_) | OpenError::Splits(_) | OpenError::Layout(_) => {
            Cow::Owned(error.to_string())
        }
    }
}

/// Describe why a run without segments cannot replace the timer's run.
pub fn empty_run_text(lang: Lang) -> &'static str {
    resolve(Label::EmptySplitsError, lang)
}

#[cfg(test)]
mod tests {
    //! Delivery-time text for each failure kind, in every language.

    use crate::{localization::SUPPORTED_LANGUAGES, ui::document_errors::*};
    use std::io;

    #[test]
    fn the_application_s_own_failures_are_localized_and_causes_are_verbatim() {
        let cause = io::Error::other("fixture: disk failure");
        let diagnostic = cause.to_string();
        let io_error = OpenError::Io(cause);

        for &lang in SUPPORTED_LANGUAGES {
            assert_eq!(
                open_error_text(&OpenError::EmptyRun, lang),
                resolve(Label::EmptySplitsError, lang)
            );
            assert_eq!(empty_run_text(lang), resolve(Label::EmptySplitsError, lang));
            assert_eq!(
                open_error_text(&OpenError::SavedAsDifferentType, lang),
                resolve(Label::FileSavedAsDifferentType, lang)
            );
            assert_eq!(open_error_text(&io_error, lang), diagnostic);
        }
    }

    #[test]
    fn each_kind_has_its_own_open_failure_title() {
        assert!(matches!(
            open_failed_title(Kind::Splits),
            Label::OpenSplitsFailedTitle
        ));
        assert!(matches!(
            open_failed_title(Kind::Layout),
            Label::OpenLayoutFailedTitle
        ));
    }
}
