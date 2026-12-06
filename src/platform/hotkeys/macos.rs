//! UI-thread entry points to the owning hotkey crate's native permission API.
//!
//! Queries happen only when opening Settings or after its explicit action. The
//! dependency selects the required native privilege and owns all FFI; this app
//! neither duplicates that policy nor requests access from startup or drawing.

use crate::platform::hotkeys::PermissionHelp;
use livesplit_core::{
    hotkey::{Error, Result},
    hotkey_system,
};

pub fn settings_help() -> Option<PermissionHelp> {
    // Granted access and failures that name no grant both leave Settings with
    // its explicit retry, which requests access and initializes the hook again.
    Some(match hotkey_system::check_permission() {
        Err(Error::PermissionRequired(permission)) => PermissionHelp::Required(permission),
        _ => PermissionHelp::Retry,
    })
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
