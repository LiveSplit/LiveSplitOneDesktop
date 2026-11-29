//! Owns the location and gzip encoding of disposable downloads. Callers supply
//! filenames and serialize their formats on a blocking worker. Complete files
//! are replaced atomically. Callers appending members own locking and recovery.

use crate::storage::{
    project_dirs,
    replacement::{self, Contents},
};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

/// Resolve an application-owned filename in the platform cache directory.
pub fn path(filename: &str) -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.cache_dir().join(filename))
}

/// Read through the gzip trailer so a truncated file or bad checksum is
/// rejected before the caller adopts any of its contents.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    MultiGzDecoder::new(File::open(path)?).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Publish a complete compressed file only after serialization and the gzip
/// trailer have both succeeded.
pub fn write(
    path: &Path,
    serialize: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    replacement::write(path, Contents::Document, |file| {
        write_member(file, serialize)
    })?;
    Ok(())
}

/// Finish a complete gzip member before returning to the file's owner. Buffer
/// small serializer writes so JSON punctuation doesn't hit the compressor one
/// byte at a time. A journal can append a new member without rewriting old ones.
pub fn write_member(
    file: &mut File,
    serialize: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    let mut writer = BufWriter::new(GzEncoder::new(file, Compression::default()));
    serialize(&mut writer)?;
    writer
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_replacement_preserves_the_previous_gzip_and_a_bad_trailer_is_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cache").join("list.gz");
        let contents = "ゲーム\n".repeat(256);
        write(&path, |out| out.write_all(contents.as_bytes())).unwrap();
        let mut compressed = fs::read(&path).unwrap();
        assert!(compressed.len() < contents.len());

        let failed = write(&path, |out| {
            out.write_all(b"incomplete refresh")?;
            Err(io::Error::other("interrupted"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read(&path).unwrap(), compressed);
        assert_eq!(read(&path).unwrap(), contents.as_bytes());

        *compressed.last_mut().unwrap() ^= 1;
        fs::write(&path, compressed).unwrap();
        assert!(read(&path).is_err());
    }
}
