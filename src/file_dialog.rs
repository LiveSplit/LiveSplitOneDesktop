//! Image file choosers and reading the chosen image's bytes.
//!
//! Callers provide localized titles and own image interpretation and error
//! dialogs. A read failure's description keeps the chosen path. Showing the
//! chooser and routing its answer belong to the application's file choices.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;
use livesplit_gui::file_chooser::FileChooser;
use std::{fs, path::Path};

// The supported image formats are identical for icons and layout backgrounds;
// decoding and size limits belong to their respective image consumers.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico"];

/// A chooser for one image file, titled by the caller.
pub fn image_chooser(title: &str, lang: Lang) -> FileChooser {
    FileChooser::open(title).filter(resolve(Label::Image, lang), IMAGE_EXTENSIONS)
}

/// The chosen image's bytes, or the path and technical failure.
pub fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use crate::{
        file_dialog::*,
        localization::{Label, SUPPORTED_LANGUAGES, resolve},
    };
    use livesplit_gui::file_chooser::Mode;

    #[test]
    fn image_choosers_open_one_localized_image_filter() {
        for &lang in SUPPORTED_LANGUAGES {
            let chooser = image_chooser("fixture.title", lang);
            assert_eq!(chooser.mode, Mode::Open);
            assert_eq!(chooser.title, "fixture.title");
            let [filter] = chooser.filters.as_slice() else {
                panic!("an image chooser offers exactly the image filter");
            };
            assert_eq!(filter.name, resolve(Label::Image, lang));
            assert_eq!(filter.extensions, IMAGE_EXTENSIONS);
        }
    }

    #[test]
    fn image_reads_return_bytes_or_the_path_with_the_failure() {
        let directory = tempfile::tempdir().unwrap();
        let selected = directory.path().join("selected.png");
        let error = read_image(&selected).unwrap_err();
        assert!(error.contains(&selected.display().to_string()));
        assert!(!selected.exists());

        let bytes = b"fixture.image.bytes";
        fs::write(&selected, bytes).unwrap();
        assert_eq!(read_image(&selected).unwrap(), bytes);
    }
}
