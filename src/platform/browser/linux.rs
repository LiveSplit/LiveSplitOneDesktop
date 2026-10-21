//! Linux browser-launch policy through the shared process facility.
//!
//! Preserve the existing opener and error contract. URL validation and reporting
//! belong to the caller; no application, window or child lifetime is retained.

use crate::platform::browser::portable;
use std::io;

// Executable resolved through PATH, with the URL supplied as its single argument.
const BROWSER_OPENER: &str = "xdg-open";

pub fn open(url: &str) -> io::Result<()> {
    portable::open_with(BROWSER_OPENER, url)
}
