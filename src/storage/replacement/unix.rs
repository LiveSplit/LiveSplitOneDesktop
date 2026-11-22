//! Stages files on Unix with the destination's ownership and access mode.
//! Platform ACLs are applied before writing. A failure to preserve ownership
//! aborts the save while the original file is still in place.

use crate::storage::replacement::Contents;
#[cfg(target_os = "linux")]
use crate::storage::replacement::linux::copy_acl;
#[cfg(target_os = "macos")]
use crate::storage::replacement::macos::copy_acl;
use std::{
    fs::{File, Permissions},
    io,
    os::unix::fs::{self, MetadataExt, PermissionsExt},
    path::Path,
};
use tempfile::{Builder, NamedTempFile};

pub fn stage(
    parent: &Path,
    original: Option<&File>,
    contents: Contents,
) -> io::Result<NamedTempFile> {
    let mut builder = Builder::new();
    if original.is_none() && matches!(contents, Contents::Document) {
        // As with File::create, the process umask restricts this creation mode.
        builder.permissions(Permissions::from_mode(0o666));
    }
    let staged = builder.tempfile_in(parent)?;

    if let Some(original) = original {
        let from = original.metadata()?;
        let to = staged.as_file().metadata()?;
        let uid = (from.uid() != to.uid()).then_some(from.uid());
        let gid = (from.gid() != to.gid()).then_some(from.gid());
        if uid.is_some() || gid.is_some() {
            fs::fchown(staged.as_file(), uid, gid)?;
        }
        // Rewriting document data must not transfer set-id executable bits.
        staged
            .as_file()
            .set_permissions(Permissions::from_mode(from.mode() & 0o777))?;
        copy_acl(original, staged.as_file())?;
    }

    Ok(staged)
}
