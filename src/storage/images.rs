//! Reads the selected image file. Window owners interpret the bytes and present
//! failures with the original file path.

use std::{fs, path::Path};

/// The chosen image's bytes, or the path and technical failure.
pub fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use crate::storage::images::read_image;
    use std::fs;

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
