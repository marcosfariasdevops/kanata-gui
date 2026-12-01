//! File helpers for what the app writes: private directories and atomic file replacement
//! (ADR 0004). The preset store uses them; so does anything else that writes a file kanata or the
//! user reads (active.kbd, the unit file).

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

/// Creates `path` and its missing parents with mode 0700.
///
/// # Errors
/// Any I/O error from creating a directory.
pub fn create_private_dir_all(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Replaces `path` with `data` atomically, with mode 0600: the bytes go to a dot-prefixed
/// `.tmp` file in the same directory, are fsynced, and the file is renamed over the target; then
/// the directory is fsynced. A reader sees the old file or the new one, never a partial one. On
/// failure the old file is untouched and the temp file is removed.
///
/// # Errors
/// Any I/O error; `path` must have a parent directory and a file name.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "no parent or file name",
        ));
    };
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let tmp = dir.join(format!(
        ".{}.{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        // why: best effort; the write error is the one worth reporting
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// True for the names `write_atomic` gives its temp files: a leading dot and a `.tmp` ending.
#[must_use]
pub fn is_tmp_name(name: &OsStr) -> bool {
    let n = name.to_string_lossy();
    n.starts_with('.') && n.ends_with(".tmp")
}

/// Removes the temp files a crashed `write_atomic` left in `dir`.
///
/// # Errors
/// Any I/O error from reading the directory or removing a file.
pub fn remove_stale_tmp(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if is_tmp_name(&entry.file_name()) && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh directory under the system temp dir, removed on drop.
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new() -> TempDir {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "kanata-gui-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::TempDir;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn write_replaces_the_file_and_leaves_no_temp() {
        let d = TempDir::new();
        let f = d.path().join("a.json");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"two");
        assert_eq!(names(d.path()), ["a.json"]);
        assert_eq!(
            fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn failed_write_keeps_the_old_file_and_removes_the_temp() {
        let d = TempDir::new();
        // renaming a file over a directory fails
        let target = d.path().join("t");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), "x").unwrap();
        assert!(write_atomic(&target, b"data").is_err());
        assert_eq!(names(d.path()), ["t"]);
        assert_eq!(names(&target), ["keep"]);
    }

    #[test]
    fn private_dirs_are_0700() {
        let d = TempDir::new();
        let p = d.path().join("a/b");
        create_private_dir_all(&p).unwrap();
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }

    #[test]
    fn stale_temp_files_are_removed_and_others_kept() {
        let d = TempDir::new();
        fs::write(d.path().join(".a.json.1.0.tmp"), "half").unwrap();
        fs::write(d.path().join("a.json"), "{}").unwrap();
        fs::write(d.path().join("b.tmp"), "user file").unwrap();
        remove_stale_tmp(d.path()).unwrap();
        assert_eq!(names(d.path()), ["a.json", "b.tmp"]);
    }
}
