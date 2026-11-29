//! Stages user documents and preferences beside their final destination. Callers
//! serialize before publishing and update application state only after success.
//! Permissions belong to the platform adapters. Rename commits one directory
//! entry; other hard links and open readers retain the previous complete file.

use same_file::Handle;
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    rc::Rc,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix::stage;
#[cfg(windows)]
use windows::stage;

#[cfg(test)]
mod tests;

/// Documents use the normal file creation mode. New preferences may hold
/// credentials and are private on Unix. Existing files keep their access policy.
#[derive(Clone, Copy)]
pub enum Contents {
    Document,
    Preferences,
}

/// Whether the caller has permission to replace the named directory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overwrite {
    Allow,
    CreateNew,
}

/// The opened object and resolved directory entry identify a snapshot. Object
/// identity alone cannot distinguish two hard links after replacing just one.
#[derive(Clone)]
pub struct Source {
    target: PathBuf,
    identity: Rc<Handle>,
}

impl Source {
    pub fn open(path: &Path) -> io::Result<(Self, File)> {
        let target = fs::canonicalize(path)?;
        let file = File::open(&target)?;
        let source = Self::from_file(target, &file)?;
        Ok((source, file))
    }

    fn from_file(target: PathBuf, file: &File) -> io::Result<Self> {
        Ok(Self {
            target,
            identity: Rc::new(Handle::from_file(file.try_clone()?)?),
        })
    }
}

/// All fallible identity queries for this receipt precede the rename. A caller
/// cannot observe a failed save after the new bytes are already in place.
pub struct Replacement {
    previous: Option<Handle>,
    installed: Source,
}

impl Replacement {
    /// Return the new identity when this save updated the pending entry. A
    /// case alias on a case-insensitive volume can have a different spelling.
    /// For that ambiguous case, inspect only file identity, never file contents.
    pub fn successor(&self, source: &Source) -> io::Result<Option<Source>> {
        if source.target == self.installed.target {
            return Ok(Some(self.installed.clone()));
        }

        if self.previous.as_ref() == Some(&source.identity) {
            match Handle::from_path(&source.target) {
                Ok(current) if current == *self.installed.identity => {
                    return Ok(Some(self.installed.clone()));
                }
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }

        Ok(None)
    }
}

/// Follow existing symbolic links, including a relative link whose final file
/// does not exist yet. Canonicalizing the parent anchors a new sibling on the
/// same volume and supports a bare filename in the current working directory.
fn destination(path: &Path) -> io::Result<PathBuf> {
    let mut path = std::path::absolute(path)?;
    loop {
        match fs::canonicalize(&path) {
            Ok(target) => return Ok(target),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_symlink() => {
                path = parent.join(fs::read_link(&path)?);
            }
            Ok(_) => return Err(ErrorKind::NotFound.into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
                return Ok(fs::canonicalize(parent)?.join(name));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Write and sync the complete payload before switching names. An error in
/// the writer, sync or rename drops the temporary file. A previously absent
/// destination is claimed without overwriting a file created in the meantime.
pub fn write(
    path: &Path,
    contents: Contents,
    writer: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<Replacement> {
    Overwrite::Allow.write(path, contents, writer)
}

impl Overwrite {
    pub fn write(
        self,
        path: &Path,
        contents: Contents,
        writer: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<Replacement> {
        let (target, original) = match self {
            Self::CreateNew => {
                // Resolve only the parent. Even a dangling symlink at the new
                // name is a collision, never permission to create its target.
                let path = std::path::absolute(path)?;
                let parent = fs::canonicalize(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
                (
                    parent.join(path.file_name().ok_or(ErrorKind::InvalidInput)?),
                    None,
                )
            }
            Self::Allow => {
                let target = destination(path)?;
                let original = match fs::metadata(&target) {
                    Ok(metadata) => {
                        // Renaming needs directory access and could otherwise bypass a
                        // read-only file. Never open a FIFO or device as a staging source.
                        if !metadata.is_file() || metadata.permissions().readonly() {
                            return Err(ErrorKind::PermissionDenied.into());
                        }
                        Some(File::options().write(true).open(&target)?)
                    }
                    Err(error) if error.kind() == ErrorKind::NotFound => None,
                    Err(error) => return Err(error),
                };
                (target, original)
            }
        };
        let parent = target.parent().ok_or(ErrorKind::InvalidInput)?;

        let mut temporary = stage(parent, original.as_ref(), contents)?;
        writer(temporary.as_file_mut())?;
        temporary.as_file().sync_all()?;
        let installed = Source::from_file(target, temporary.as_file())?;
        let previous = original.map(Handle::from_file).transpose()?;

        if previous.is_some() {
            // std's replacement operation supports open, delete-shared Win32
            // handles, including the ones retaining our snapshots. The staging
            // file for an existing destination has normal attributes on Windows.
            fs::rename(temporary.path(), &installed.target)?;
            temporary.disable_cleanup(true);
        } else {
            temporary
                .persist_noclobber(&installed.target)
                .map_err(|error| error.error)?;
        }

        Ok(Replacement {
            previous,
            installed,
        })
    }
}
