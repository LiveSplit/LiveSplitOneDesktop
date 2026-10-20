//! Catalog-link validation before delegation to the native browser backend.
//!
//! URL policy stays with the catalog; platform/browser owns native launching.
//! Callers retain error handling and receive the validation/launch result as is.

use crate::{auto_splitter_catalog, platform::browser};
use std::io;

/// Open catalog links as URLs, never as shell command text. In particular a
/// remote URL containing '&' must not become a second command on Windows.
pub fn open(url: &str) -> io::Result<()> {
    if !auto_splitter_catalog::is_web_url(url) || url.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    browser::open_catalog_link(url)
}
