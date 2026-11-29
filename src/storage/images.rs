//! Reads the selected image file. Window owners interpret the bytes and present
//! failures with the original file path.

use std::{fs, path::Path};

/// The chosen image's bytes, or the path and technical failure.
pub fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// Finder and file managers filter by name during a drag. Validate the actual
/// encoded image on release before replacing an existing icon or background.
pub fn read_dropped_image(path: &Path) -> Result<Vec<u8>, String> {
    // A file manager can offer directories and named pipes as well as files.
    // In particular, opening a named pipe here could block the UI thread
    // indefinitely while it waits for a writer.
    let metadata = fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(path.display().to_string());
    }
    let bytes = read_image(path)?;
    image::load_from_memory(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use crate::storage::images::{read_dropped_image, read_image};
    use std::fs;

    #[test]
    fn a_directory_named_like_an_image_is_rejected_without_opening_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("art.png");
        fs::create_dir(&path).unwrap();
        assert!(
            read_dropped_image(&path)
                .unwrap_err()
                .contains(&path.display().to_string())
        );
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
