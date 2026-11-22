//! Copies Linux access ACLs to a staged file before user data is written.
//! A directory default ACL on the temporary file can differ from the saved
//! file's ACL, even when their traditional owner/group/other modes agree.

use std::{fs::File, io};
use xattr::FileExt;

pub fn copy_acl(original: &File, staged: &File) -> io::Result<()> {
    const ACL: &str = "system.posix_acl_access";
    let acl = match original.get_xattr(ACL) {
        Err(error) if error.kind() == io::ErrorKind::Unsupported => return Ok(()),
        result => result?,
    };
    match acl {
        Some(acl) => staged.set_xattr(ACL, &acl),
        None if staged.get_xattr(ACL)?.is_some() => staged.remove_xattr(ACL),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use crate::storage::replacement::{self as file_replacement, Contents};
    use std::{
        fs::{self, File},
        io::Write,
        path::Path,
        process::Command,
    };
    use xattr::FileExt;

    #[track_caller]
    fn set_acl(path: &Path, entry: &str) {
        let result = Command::new("setfacl")
            .args(["-m", entry])
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    #[ignore = "requires setfacl and a filesystem with native POSIX ACL support"]
    fn replacement_preserves_explicit_acl_and_excludes_unwanted_inherited_acl() {
        let dir = tempfile::tempdir().unwrap();
        let explicit = dir.path().join("explicit");
        let plain = dir.path().join("plain");
        fs::write(&plain, b"plain").unwrap();
        fs::write(&explicit, b"restricted").unwrap();

        // The unprivileged numeric principal needs no matching local account.
        // A newly created sibling would otherwise inherit extra access from
        // the directory, including for the file which had no extended ACL.
        set_acl(&explicit, "u:65534:r--");
        set_acl(dir.path(), "d:u:65534:rwx");
        for (path, has_acl) in [(explicit, true), (plain, false)] {
            let acl = || {
                File::open(&path)
                    .unwrap()
                    .get_xattr("system.posix_acl_access")
                    .unwrap()
            };
            let before = acl();
            assert_eq!(before.is_some(), has_acl);
            file_replacement::write(&path, Contents::Preferences, |file| {
                file.write_all(b"updated")
            })
            .unwrap();
            assert_eq!(acl(), before);
        }
    }
}
