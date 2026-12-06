//! Maps typed hotkey access errors to the application's localized guidance.
//! The platform queries permission and supplies the original error.

use crate::localization::{self, Label};
use livesplit_core::{
    Lang,
    hotkey::{Error, Permission},
};

/// Translate the dependency's typed permission identifier, without inferring an
/// OS privilege from its English diagnostic or querying native state.
pub fn permission_description(error: &Error) -> Option<Label> {
    match error {
        Error::PermissionRequired(permission) => required_permission(*permission),
        _ => None,
    }
}

/// Guidance for one missing grant. The dependency may add permissions, so one
/// without its own text yields `None` and callers keep their generic guidance.
pub fn required_permission(permission: Permission) -> Option<Label> {
    match permission {
        Permission::InputMonitoring => Some(Label::HotkeyInputMonitoringRequired),
        Permission::Accessibility => Some(Label::HotkeyAccessibilityRequired),
        _ => None,
    }
}

/// Startup failures retain generic guidance unless the dependency identifies a
/// missing grant. No current error means Settings is offering an explicit retry.
pub fn access_help(error: Option<&Error>) -> Label {
    error.map_or(Label::HotkeyPermissionRetryHelp, |error| {
        permission_description(error).unwrap_or(Label::HotkeysUnavailableDescription)
    })
}

/// Format a startup failure once. Known grants already have localized guidance;
/// keep their English technical diagnostic in logs rather than duplicating it in
/// the dialog. Other backend errors retain their actionable technical details.
pub fn failure_description(error: &Error, lang: Lang) -> String {
    let guidance = localization::resolve(access_help(Some(error)), lang);

    if matches!(error, Error::PermissionRequired(_)) {
        guidance.to_owned()
    } else {
        format!("{guidance}\n\n{error}")
    }
}

#[cfg(test)]
mod permission_tests {
    use crate::localization::{
        self, Label,
        hotkeys::{access_help, permission_description},
    };

    use livesplit_core::hotkey::{Error, Permission};

    #[test]
    fn typed_permission_guidance_and_retry_help_use_every_language_table() {
        for &lang in localization::SUPPORTED_LANGUAGES {
            for (permission, label) in [
                (
                    Permission::InputMonitoring,
                    Label::HotkeyInputMonitoringRequired,
                ),
                (
                    Permission::Accessibility,
                    Label::HotkeyAccessibilityRequired,
                ),
            ] {
                let error = Error::PermissionRequired(permission);

                assert_eq!(
                    localization::resolve(access_help(Some(&error)), lang),
                    localization::resolve(label, lang)
                );
            }

            assert!(permission_description(&Error::AlreadyRegistered).is_none());

            assert_eq!(
                localization::resolve(access_help(Some(&Error::AlreadyRegistered)), lang),
                localization::resolve(Label::HotkeysUnavailableDescription, lang)
            );

            assert_eq!(
                localization::resolve(access_help(None), lang),
                localization::resolve(Label::HotkeyPermissionRetryHelp, lang)
            );
        }
    }
}
