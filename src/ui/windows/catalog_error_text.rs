//! Localized presentation of structured catalog failures, independent of widgets.
//!
//! The catalog service owns failure kinds and diagnostic content. Callers supply
//! the effective language when displaying a result, preserving language changes
//! while work is pending. This module neither selects language nor performs I/O;
//! callers retain the error while borrowing diagnostic text.

use crate::{
    integrations::auto_splitter_catalog::CatalogError,
    localization::{Label, resolve},
};
use livesplit_core::Lang;

/// Resolve built-in failures and preserve external/module diagnostics verbatim.
pub fn catalog_error_text(error: &CatalogError, lang: Lang) -> &str {
    let label = match error {
        CatalogError::InvalidDownload => Label::InvalidAutoSplitterDownload,
        CatalogError::NoDataDirectory => Label::AutoSplitterDataDirectoryUnavailable,
        CatalogError::InvalidCatalog => Label::InvalidAutoSplitterCatalog,
        CatalogError::Unavailable => Label::NoCompatibleAutoSplitters,
        CatalogError::Diagnostic(message) => return message,
    };

    resolve(label, lang)
}

#[cfg(test)]
mod tests {
    //! Checks table selection and borrowed diagnostic preservation with explicit
    //! languages only; no service work, global preference changes or native UI.

    use crate::{localization::SUPPORTED_LANGUAGES, ui::windows::catalog_error_text::*};

    #[test]
    fn structured_failures_use_the_supplied_language_at_each_presentation() {
        for (error, label) in [
            (
                CatalogError::InvalidDownload,
                Label::InvalidAutoSplitterDownload,
            ),
            (
                CatalogError::NoDataDirectory,
                Label::AutoSplitterDataDirectoryUnavailable,
            ),
            (
                CatalogError::InvalidCatalog,
                Label::InvalidAutoSplitterCatalog,
            ),
            (CatalogError::Unavailable, Label::NoCompatibleAutoSplitters),
        ] {
            let diagnostic = error.to_string();

            for &lang in SUPPORTED_LANGUAGES {
                assert_eq!(catalog_error_text(&error, lang), resolve(label, lang));
                assert_eq!(error.to_string(), diagnostic);
            }
        }
    }

    #[test]
    fn external_diagnostics_are_borrowed_verbatim_in_every_language() {
        let message = "  module: <tag> {details}\n診断\r\n".to_owned();
        let error = CatalogError::Diagnostic(message.clone());
        let CatalogError::Diagnostic(stored) = &error else {
            unreachable!("the fixture retains its diagnostic variant");
        };

        for &lang in SUPPORTED_LANGUAGES {
            let text = catalog_error_text(&error, lang);
            assert_eq!(text, message);
            assert_eq!(text.as_ptr(), stored.as_ptr());
        }

        assert_eq!(error.to_string(), message);
    }
}
