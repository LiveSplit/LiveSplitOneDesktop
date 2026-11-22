//! Copies the Darwin extended ACL exactly between open files before staging
//! user data. The Unix adapter separately preserves the owner, group and mode.

use std::{
    ffi::{c_int, c_void},
    fs::File,
    io,
    os::fd::AsRawFd,
    ptr::NonNull,
};

// The descriptor-based interfaces from Darwin's <sys/acl.h> operate on its
// extended ACL. copyfile(COPYFILE_ACL) would merge inherited directory entries
// into the source ACL, which can grant access the original file did not have.
unsafe extern "C" {
    fn acl_get_fd(fd: c_int) -> *mut c_void;
    fn acl_init(count: c_int) -> *mut c_void;
    fn acl_set_fd(fd: c_int, acl: *mut c_void) -> c_int;
    fn acl_free(acl: *mut c_void) -> c_int;
}

struct Acl(NonNull<c_void>);

impl Acl {
    fn read(file: &File) -> io::Result<Option<Self>> {
        // SAFETY: The descriptor remains valid; Darwin returns an owned ACL
        // or null with errno set (ENOENT also means the file has no ACL).
        let acl = unsafe { acl_get_fd(file.as_raw_fd()) };
        if let Some(acl) = NonNull::new(acl) {
            return Ok(Some(Self(acl)));
        }

        let error = io::Error::last_os_error();
        match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::Unsupported => Ok(None),
            _ => Err(error),
        }
    }

    fn empty() -> io::Result<Self> {
        // SAFETY: Zero is a valid initial entry count. A successful result
        // is an owned ACL released by Drop, just like the result of acl_get_fd.
        NonNull::new(unsafe { acl_init(0) })
            .map(Self)
            .ok_or_else(io::Error::last_os_error)
    }
}

impl Drop for Acl {
    fn drop(&mut self) {
        // SAFETY: This allocation came from Darwin's ACL API and is owned once.
        unsafe {
            acl_free(self.0.as_ptr());
        }
    }
}

pub fn copy_acl(original: &File, staged: &File) -> io::Result<()> {
    let acl = match Acl::read(original)? {
        Some(acl) => acl,
        None if Acl::read(staged)?.is_some() => Acl::empty()?,
        None => return Ok(()),
    };

    // SAFETY: Both the destination descriptor and the ACL remain live for
    // this synchronous call. It copies the entries without taking ownership.
    if unsafe { acl_set_fd(staged.as_raw_fd(), acl.0.as_ptr()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use crate::storage::replacement::{self as file_replacement, Contents};
    use std::{fs, io::Write, path::Path, process::Command};

    #[track_caller]
    fn entries(path: &Path) -> Vec<String> {
        let result = Command::new("/bin/ls")
            .arg("-lde")
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        // Skip the listing's filename, timestamps and owner. The remaining
        // lines contain the ordered ACL entries, including inheritance flags.
        String::from_utf8(result.stdout)
            .unwrap()
            .lines()
            .skip(1)
            .map(str::to_owned)
            .collect()
    }

    #[track_caller]
    fn add_access(path: &Path, entry: &str) {
        let result = Command::new("/bin/chmod")
            .args(["+a", entry])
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
    #[ignore = "requires native Darwin extended ACLs on the test volume"]
    fn replacement_preserves_explicit_acl_and_excludes_unwanted_inherited_acl() {
        let dir = tempfile::tempdir().unwrap();
        let explicit = dir.path().join("explicit");
        let plain = dir.path().join("plain");
        fs::write(&explicit, b"first").unwrap();
        fs::write(&plain, b"second").unwrap();
        let original = entries(&plain);
        add_access(&explicit, "everyone allow readattr");
        assert_ne!(entries(&explicit), original);
        add_access(dir.path(), "everyone allow readattr,file_inherit");

        for path in [explicit, plain] {
            let before = entries(&path);
            file_replacement::write(&path, Contents::Preferences, |file| {
                file.write_all(b"updated")
            })
            .unwrap();
            assert_eq!(entries(&path), before);
        }
    }
}
