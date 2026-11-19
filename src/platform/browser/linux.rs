//! Opens validated web URLs through the system's xdg-open command. The shared
//! process backend owns waiting and reaping. No UI state crosses this boundary.

use crate::platform::browser::portable;
use std::io;
use url::Url;

pub async fn open(url: Url) -> io::Result<()> {
    portable::open_with("xdg-open", url.as_str()).await
}
