//! Native chooser configuration and selected image-byte loading.
//!
//! Callers provide localized titles and own image interpretation and error
//! dialogs. Cancellation is distinct from a read failure, whose diagnostic keeps
//! the selected path. No picker or result is retained after the synchronous call.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;
use rfd::FileDialog;
use std::{
    fs,
    path::{Path, PathBuf},
};

// The supported image formats are identical for icons and layout backgrounds;
// decoding and size limits belong to their respective image consumers.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico"];

/// Return selected bytes, quiet cancellation, or the path and technical failure.
/// The caller supplies the title and presents errors with its own window owner.
pub fn choose_image_bytes(title: &str, lang: Lang) -> Result<Option<Vec<u8>>, String> {
    read_selected_image(
        FileDialog::new()
            .set_title(title)
            .add_filter(resolve(Label::Image, lang), IMAGE_EXTENSIONS)
            .pick_file(),
    )
}

fn read_selected_image(path: Option<PathBuf>) -> Result<Option<Vec<u8>>, String> {
    path.map(|path| fs::read(&path).map_err(|error| format!("{}: {error}", path.display())))
        .transpose()
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;

    #[test]
    fn image_selection_distinguishes_cancellation_read_failure_and_bytes() {
        assert_matches!(read_selected_image(None), Ok(None));
        let directory = tempfile::tempdir().unwrap();
        let selected = directory.path().join("selected.png");
        let error = read_selected_image(Some(selected.clone())).unwrap_err();
        assert!(error.contains(&selected.display().to_string()));
        assert!(!selected.exists());

        let bytes = b"fixture.image.bytes";
        fs::write(&selected, bytes).unwrap();

        assert_eq!(
            read_selected_image(Some(selected)).unwrap().as_deref(),
            Some(bytes.as_slice())
        );
    }
}
