use std::path::Path;

/// Seeds a native file dialog from the path the UI is currently showing.
///
/// Many of our open / save entry points are stateless buttons spread across
/// independent windows, so relying on the platform dialog to remember the last
/// directory produces inconsistent behavior. By always deriving the dialog's
/// initial directory and suggested file name from the current value that the
/// user is editing, every caller gets the same "reopen where I already am"
/// behavior without duplicating the path juggling logic.
///
/// The helper intentionally accepts both existing and non-existing paths:
/// existing files re-open in their directory with the file name selected, while
/// paths that do not exist yet still contribute their parent directory and leaf
/// name. That matters for save-as flows and for editable path text boxes where
/// the user may already have typed the next target before opening the chooser.
pub fn with_initial_path(
    mut dialog: rfd::FileDialog,
    current_path: Option<&Path>,
) -> rfd::FileDialog {
    let Some(current_path) = current_path.filter(|path| !path.as_os_str().is_empty()) else {
        return dialog;
    };

    if current_path.is_dir() {
        return dialog.set_directory(current_path);
    }

    if let Some(parent) = current_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        dialog = dialog.set_directory(parent);
    }

    if let Some(file_name) = current_path.file_name().and_then(|name| name.to_str()) {
        dialog = dialog.set_file_name(file_name.to_owned());
    }

    dialog
}
