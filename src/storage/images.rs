//! Reads the selected image file. Window owners interpret the bytes and present
//! failures with the original file path.

use std::{
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

/// Why an image file could not be used. It displays as the path, followed by
/// the technical failure where there is one, for the owner's error dialog.
#[derive(Debug)]
pub enum ReadError {
    /// The file could not be inspected or read.
    Io { path: PathBuf, source: io::Error },
    /// The path names something other than a file, such as a directory.
    NotAFile { path: PathBuf },
    /// The bytes are not an image the decoder understands.
    Decode {
        path: PathBuf,
        source: image::ImageError,
    },
}

impl ReadError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::NotAFile { path } => write!(f, "{}", path.display()),
            Self::Decode { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl Error for ReadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::NotAFile { .. } => None,
            Self::Decode { source, .. } => Some(source),
        }
    }
}

/// The chosen image's bytes.
pub fn read_image(path: &Path) -> Result<Vec<u8>, ReadError> {
    fs::read(path).map_err(|error| ReadError::io(path, error))
}

/// Finder and file managers filter by name during a drag. Validate the actual
/// encoded image on release before replacing an existing icon or background.
pub fn read_dropped_image(path: &Path) -> Result<Vec<u8>, ReadError> {
    // A file manager can offer directories and named pipes as well as files.
    // In particular, opening a named pipe here could block the UI thread
    // indefinitely while it waits for a writer.
    let metadata = fs::metadata(path).map_err(|error| ReadError::io(path, error))?;
    if !metadata.is_file() {
        return Err(ReadError::NotAFile {
            path: path.to_owned(),
        });
    }
    let bytes = read_image(path)?;
    image::load_from_memory(&bytes).map_err(|source| ReadError::Decode {
        path: path.to_owned(),
        source,
    })?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use crate::storage::images::{ReadError, read_dropped_image, read_image};
    use std::{error::Error, fs, io};

    #[test]
    fn a_directory_named_like_an_image_is_rejected_without_opening_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("art.png");
        fs::create_dir(&path).unwrap();

        let error = read_dropped_image(&path).unwrap_err();
        assert!(
            matches!(&error, ReadError::NotAFile { path: reported } if *reported == path),
            "{error:?}"
        );
        // No technical failure to report: the dialog shows the path alone.
        assert_eq!(error.to_string(), path.display().to_string());
        assert!(error.source().is_none());
    }

    #[test]
    fn image_reads_return_bytes_or_the_path_with_the_failure() {
        let directory = tempfile::tempdir().unwrap();
        let selected = directory.path().join("selected.png");

        let error = read_image(&selected).unwrap_err();
        let ReadError::Io { path, source } = &error else {
            panic!("a missing file is an I/O failure: {error:?}");
        };
        assert_eq!(*path, selected);
        assert_eq!(source.kind(), io::ErrorKind::NotFound);
        assert!(
            error
                .to_string()
                .starts_with(&selected.display().to_string())
        );
        assert!(error.source().is_some());
        assert!(!selected.exists());

        // A chosen file is read as it is; only drops validate the image.
        let bytes = b"fixture.image.bytes";
        fs::write(&selected, bytes).unwrap();
        assert_eq!(read_image(&selected).unwrap(), bytes);
    }

    #[test]
    fn a_dropped_file_that_is_not_an_image_fails_to_decode() {
        let directory = tempfile::tempdir().unwrap();
        let dropped = directory.path().join("dropped.png");
        fs::write(&dropped, b"fixture.image.bytes").unwrap();

        let error = read_dropped_image(&dropped).unwrap_err();
        assert!(
            matches!(&error, ReadError::Decode { path, .. } if *path == dropped),
            "{error:?}"
        );
        assert!(
            error
                .to_string()
                .starts_with(&dropped.display().to_string())
        );
        assert!(error.source().is_some());
    }
}
