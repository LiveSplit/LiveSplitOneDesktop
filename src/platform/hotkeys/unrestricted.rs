//! Preserve startup guidance on hosts without this native permission action.
//!
//! Missing hooks still follow their existing initialization and Settings policy.
//! No native permission query or extra Settings control is introduced here.

use crate::platform::hotkeys::PermissionHelp;
use livesplit_core::hotkey::{Error, Result};

pub fn settings_help() -> Option<PermissionHelp> {
    None
}

pub fn request() -> Result<()> {
    Err(Error::UnmatchedPreference)
}
