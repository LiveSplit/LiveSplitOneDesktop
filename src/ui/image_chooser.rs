//! Builds the image chooser shared by icon and background selection.
//!
//! Callers provide localized titles and own image interpretation and error
//! dialogs. The application owns chooser presentation and routes its answer.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;
use livesplit_gui::file_chooser::FileChooser;

use std::path::Path;

// The supported image formats are identical for icons and layout backgrounds;
// decoding and size limits belong to their respective image consumers.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico"];

/// Match the chooser on every platform, including upper-case camera filenames.
pub fn accepts_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

/// A chooser for one image file, titled by the caller.
pub fn image_chooser(title: &str, lang: Lang) -> FileChooser {
    FileChooser::open(title).filter(resolve(Label::Image, lang), IMAGE_EXTENSIONS)
}

#[cfg(test)]
mod tests {
    use crate::{
        localization::{Label, SUPPORTED_LANGUAGES, resolve},
        ui::image_chooser::*,
    };
    use livesplit_gui::file_chooser::Mode;

    #[test]
    fn file_feedback_accepts_the_same_extensions_as_the_chooser() {
        for ext in IMAGE_EXTENSIONS {
            assert!(accepts_image(Path::new(&format!(
                "icon.{}",
                ext.to_uppercase()
            ))));
        }
        assert!(!accepts_image(Path::new("icon")));
        assert!(!accepts_image(Path::new("icon.png.txt")));
    }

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
}
