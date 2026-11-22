//! Web-link validation before delegation to the native browser backend.
//!
//! Catalogs and Markdown supply their own targets; this common boundary accepts
//! web URLs only. The platform backend owns native launching, and callers retain
//! error reporting. Validation itself never opens a desktop application.

use crate::platform::browser;
pub use browser::LaunchTask;
use livesplit_gui::BackgroundExecutor;
use std::io;
use url::Url;

/// Open catalog links as URLs, never as shell command text. In particular a
/// remote URL containing '&' must not become a second command on Windows.
pub fn launch(executor: &BackgroundExecutor, url: String) -> LaunchTask {
    executor.spawn(async move { browser::open(web_url(&url)?).await })
}

/// A failed worker and a failed native opener both finish the request. The
/// caller controls how to present the error and when to discard a stale result.
pub fn take_result(task: &mut LaunchTask) -> Option<io::Result<()>> {
    task.take_result()
        .map(|result| result.map_err(io::Error::other).and_then(|outcome| outcome))
}

/// Some platforms report a dialog link's outcome immediately. Otherwise the
/// window owns delivery of the final status, while the backend owns the child.
pub fn open_from_dialog(
    url: &str,
    executor: Option<&BackgroundExecutor>,
) -> io::Result<Option<LaunchTask>> {
    browser::open_from_dialog(web_url(url)?, executor)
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
