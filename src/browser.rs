//! Catalog-link validation before delegation to the native browser backend.
//!
//! URL policy stays with the catalog; platform/browser owns native launching.
//! Callers retain error handling and receive the unchanged validation/launch result.

/// Open catalog links as URLs, never as shell command text. In particular a
/// remote URL containing '&' must not become a second command on Windows.
pub(crate) fn open(url: &str) -> std::io::Result<()> {
    if !crate::auto_splitter_catalog::is_web_url(url) || url.contains('\0') {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    crate::platform::browser::open_catalog_link(url)
}
