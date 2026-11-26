//! UI-thread entry points to the owning hotkey crate's native permission API.
//!
//! Queries happen only when opening Settings or after its explicit action. The
//! dependency selects the required native privilege and owns all FFI; this app
//! neither duplicates that policy nor requests access from startup or drawing.

use crate::localization::{
    Label,
    hotkeys::{access_help, permission_description},
};
use livesplit_core::{hotkey::Result, hotkey_system};

pub fn settings_help() -> Option<Label> {
    let error = hotkey_system::check_permission().err();
    Some(
        error
            .as_ref()
            .and_then(permission_description)
            .unwrap_or_else(|| access_help(None)),
    )
}

pub fn request() -> Result<()> {
    hotkey_system::request_permission()
}

#[cfg(test)]
mod tests {
    use livesplit_core::{
        hotkey::{Error, Permission},
        hotkey_system,
    };

    #[test]
    #[ignore = "reads native privacy grants without requesting access or creating a hook"]
    fn native_listen_permission_preflight() {
        // The app requires macOS 13, so the 10.15 Input Monitoring symbols must
        // resolve. This checks the real optional-symbol ABI without prompting.
        match hotkey_system::check_permission() {
            Ok(()) | Err(Error::PermissionRequired(Permission::InputMonitoring)) => {}
            Err(error) => panic!("unexpected native listen preflight result: {error}"),
        }
    }
}
