//! Windowless publication tests using disposable files. The writer callback
//! injects errors after bytes reach the staging file and before the rename.

use crate::storage::replacement::{Contents, Overwrite, write};
use std::{
    fs,
    io::{self, Write},
};

#[test]
fn partial_write_leaves_previous_bytes_and_cleans_up_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("timer.lss");
    fs::write(&path, b"previous complete file").unwrap();

    let result = write(&path, Contents::Document, |file| {
        file.write_all(b"partial")?;
        assert_eq!(fs::read(&path)?, b"previous complete file");
        Err(io::ErrorKind::StorageFull.into())
    });
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::StorageFull);
    assert_eq!(fs::read(&path).unwrap(), b"previous complete file");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    write(&path, Contents::Document, |file| {
        file.write_all(b"successful retry")
    })
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"successful retry");
}

#[test]
fn a_create_only_destination_never_replaces_an_existing_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("practice.lss");
    fs::write(&path, b"original").unwrap();
    let result =
        Overwrite::CreateNew.write(&path, Contents::Document, |file| file.write_all(b"other"));
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&path).unwrap(), b"original");
}

#[test]
fn failed_creation_and_late_destination_collisions_do_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.lss");
    assert!(
        write(&path, Contents::Document, |file| {
            file.write_all(b"unfinished")?;
            Err(io::ErrorKind::Interrupted.into())
        })
        .is_err()
    );
    assert!(!path.try_exists().unwrap());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

    let result = write(&path, Contents::Document, |file| {
        file.write_all(b"complete staging file")?;
        fs::write(&path, b"concurrent creator")
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"concurrent creator");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn relative_and_dangling_symlinks_keep_their_names() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    let target = dir.path().join("target");
    symlink("second", &first).unwrap();
    symlink("target", &second).unwrap();
    for contents in [b"first version", b"later version"] {
        write(&first, Contents::Document, |file| file.write_all(contents)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), contents);
        assert_eq!(
            fs::read_link(&first).unwrap(),
            std::path::Path::new("second")
        );
        assert_eq!(
            fs::read_link(&second).unwrap(),
            std::path::Path::new("target")
        );
    }
}

#[cfg(unix)]
#[test]
fn preferences_preserve_an_existing_mode_and_create_a_private_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.yml");
    write(&path, Contents::Preferences, |file| {
        file.write_all(b"first")
    })
    .unwrap();
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    write(&path, Contents::Preferences, |file| {
        file.write_all(b"second")
    })
    .unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o640
    );
}
