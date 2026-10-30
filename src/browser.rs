//! Web-link validation before delegation to the native browser backend.
//!
//! Catalogs and Markdown supply their own targets; this common boundary accepts
//! web URLs only. The platform backend owns native launching, and callers retain
//! error reporting. Validation itself never opens a desktop application.

use crate::platform::browser;
use std::io;
use url::Url;

/// Open catalog links as URLs, never as shell command text. In particular a
/// remote URL containing '&' must not become a second command on Windows.
pub fn open(url: &str) -> io::Result<()> {
    let url = web_url(url)?;
    browser::open_catalog_link(url.as_str())
}

fn web_url(value: &str) -> io::Result<Url> {
    if value.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let url = Url::parse(value).map_err(|_| io::ErrorKind::InvalidInput)?;

    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_targets_are_validated_without_launching_the_browser() {
        for target in [
            "file:///C:/timer.exe",
            "javascript:alert(1)",
            "https://example.org/\0",
        ] {
            assert!(web_url(target).is_err());
        }

        assert_eq!(
            web_url("https://example.org/?a=1&b=2").unwrap().as_str(),
            "https://example.org/?a=1&b=2",
        );
    }
}
