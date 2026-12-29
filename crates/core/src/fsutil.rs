//! File helpers for what the app writes: private directories and atomic file replacement
//! (ADR 0004). The preset store uses them; so does anything else that writes a file kanata or the
//! user reads (an instance's active file, the unit files).

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// How old a leftover temp file must be before [`remove_stale_tmp`] may remove it.
pub const STALE_AGE: Duration = Duration::from_secs(5);

/// Creates `path` and its missing parents with mode 0700, and tightens `path` itself to 0700 if it
/// already existed with a wider mode.
///
/// # Errors
/// Any I/O error from creating the directory or changing its mode.
pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Replaces `path` with `data` atomically, with mode 0600: the bytes go to a dot-prefixed
/// `.<name>.<pid>.<n>.tmp` file in the same directory, are fsynced, and the file is renamed over
/// the target; then the directory is fsynced. A reader sees the old file or the new one, never a
/// partial one. On failure the old file is untouched and the temp file is removed.
///
/// If `path` is a symlink, the file it points to is replaced (its directory holds the temp file)
/// and the link stays. A dangling link is an error.
///
/// A failure of the final directory fsync, after the rename succeeded, is ignored: the file is in
/// place and visible, only its durability across a power loss is in doubt, and failing the call
/// would make the caller treat a done write as undone.
///
/// # Errors
/// Any I/O error; `path` must have a parent directory and a file name.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    stage(path, data)?.commit()
}

/// [`write_atomic`] in two steps: the temp file is written and fsynced now, and replaces `path`
/// only on [`Staged::commit`]. Meanwhile the caller can look at the candidate where it will live,
/// such as `kanata --check` on a config whose `include` lines resolve from its directory (ADR
/// 0003). Dropping the [`Staged`] without a commit removes the temp file and leaves `path` alone.
///
/// # Errors
/// As [`write_atomic`], for the part done here.
pub fn stage(path: &Path, data: &[u8]) -> io::Result<Staged> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    stage_with(path, data, &mut || COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// `stage` with the temp file counter as a parameter, so a test can force a name clash.
fn stage_with(path: &Path, data: &[u8], next: &mut dyn FnMut() -> u32) -> io::Result<Staged> {
    stage_to(resolve_link(path)?, data, next)
}

/// Like [`write_atomic`], but a symbolic link at `path` is replaced and not followed: the data never lands in the file it
/// points to. For a file the user chose to write outside the app's own directories.
///
/// # Errors
/// As [`write_atomic`].
pub fn write_replacing(path: &Path, data: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    stage_to(path.to_owned(), data, &mut || {
        COUNTER.fetch_add(1, Ordering::Relaxed)
    })?
    .commit()
}

/// The temp file is written beside `target`, which is where `commit` renames it.
fn stage_to(target: PathBuf, data: &[u8], next: &mut dyn FnMut() -> u32) -> io::Result<Staged> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "no parent or file name",
        ));
    };
    let dir = if dir.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        dir.to_owned()
    };
    let mut attempts = 0;
    let (tmp, mut f) = loop {
        let tmp = dir.join(format!(
            ".{}.{}.{}.tmp",
            name.to_string_lossy(),
            std::process::id(),
            next()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
        {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempts < 8 => attempts += 1,
            Err(e) => return Err(e),
        }
    };
    // from here a failure drops `staged`, which removes the temp file
    let staged = Staged {
        tmp,
        target,
        dir,
        committed: false,
    };
    f.write_all(data)?;
    f.sync_all()?;
    Ok(staged)
}

/// A temp file written by [`stage`] that has not replaced its target yet.
#[derive(Debug)]
pub struct Staged {
    tmp: PathBuf,
    target: PathBuf,
    dir: PathBuf,
    committed: bool,
}

impl Staged {
    /// The temp file, in the target's directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.tmp
    }

    /// Renames the temp file over the target, then fsyncs the directory (a failure of that fsync is
    /// ignored, see [`write_atomic`]).
    ///
    /// # Errors
    /// The rename's; the temp file is then removed and the target is untouched.
    pub fn commit(mut self) -> io::Result<()> {
        fs::rename(&self.tmp, &self.target)?;
        self.committed = true;
        // why: the rename is done; see the doc comment of write_atomic on a directory fsync failure
        let _ = File::open(&self.dir).and_then(|d| d.sync_all());
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.committed {
            // why: best effort; the error that led here is the one worth reporting
            let _ = fs::remove_file(&self.tmp);
        }
    }
}

fn resolve_link(path: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(path),
        Ok(_) => Ok(path.to_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(path.to_owned()),
        Err(e) => Err(e),
    }
}

/// The pid in a temp file name of the exact shape `.<name>.<pid>.<n>.tmp` (digits in both
/// numbers, a non-empty name), or `None` for any other name.
#[must_use]
pub fn tmp_pid(file_name: &str) -> Option<u32> {
    let inner = file_name.strip_prefix('.')?.strip_suffix(".tmp")?;
    let (rest, n) = inner.rsplit_once('.')?;
    let (name, pid) = rest.rsplit_once('.')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if name.is_empty() || !digits(n) || !digits(pid) {
        return None;
    }
    pid.parse().ok()
}

/// Removes the temp files a crashed `write_atomic` left in `dir`: files of the exact shape
/// `.<name>.<pid>.<n>.tmp` whose pid is not alive (`proc_root/<pid>` does not exist; pass `/proc`)
/// and that were last modified at least `min_age` ago (pass [`STALE_AGE`]). A file that vanishes
/// meanwhile is not an error.
///
/// # Errors
/// Any I/O error from reading the directory or removing a file, except a file already gone.
pub fn remove_stale_tmp(dir: &Path, proc_root: &Path, min_age: Duration) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Some(pid) = entry.file_name().to_str().and_then(tmp_pid) else {
            continue;
        };
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.is_file() || proc_root.join(pid.to_string()).exists() {
            continue;
        }
        let age = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .unwrap_or(Duration::MAX);
        if age < min_age {
            continue;
        }
        match fs::remove_file(entry.path()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh directory under the system temp dir, removed on drop.
    pub struct TempDir(PathBuf);

    impl TempDir {
        /// Creates a directory no one else made: a leftover of the same name is skipped.
        pub fn new() -> TempDir {
            static N: AtomicU32 = AtomicU32::new(0);
            loop {
                let p = std::env::temp_dir().join(format!(
                    "kanata-gui-test-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::Relaxed)
                ));
                match std::fs::create_dir(&p) {
                    Ok(()) => return TempDir(p),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(e) => panic!("cannot create a temp dir: {e}"),
                }
            }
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
    use std::os::unix::fs::symlink;

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn write_replaces_the_file_and_leaves_no_temp() {
        let d = TempDir::new();
        let f = d.path().join("a.json");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"two");
        assert_eq!(names(d.path()), ["a.json"]);
        assert_eq!(mode(&f), 0o600);
    }

    #[test]
    fn failed_write_keeps_the_old_file_and_removes_the_temp() {
        let d = TempDir::new();
        // renaming a file over a non-empty directory fails
        let target = d.path().join("t");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), "x").unwrap();
        assert!(write_atomic(&target, b"data").is_err());
        assert_eq!(names(d.path()), ["t"]);
        assert_eq!(names(&target), ["keep"]);
    }

    #[test]
    fn a_temp_name_clash_is_retried_with_the_next_counter() {
        let d = TempDir::new();
        let pid = std::process::id();
        fs::write(d.path().join(format!(".t.{pid}.5.tmp")), "other writer").unwrap();
        let mut seq = [5, 5, 6].into_iter();
        stage_with(&d.path().join("t"), b"data", &mut || seq.next().unwrap())
            .unwrap()
            .commit()
            .unwrap();
        assert_eq!(fs::read(d.path().join("t")).unwrap(), b"data");
        assert_eq!(
            fs::read(d.path().join(format!(".t.{pid}.5.tmp"))).unwrap(),
            b"other writer"
        );
    }

    #[test]
    fn a_staged_file_replaces_the_target_only_on_commit() {
        let d = TempDir::new();
        let f = d.path().join("active.kbd");
        fs::write(&f, "old").unwrap();
        let staged = stage(&f, b"new").unwrap();
        assert_eq!(staged.path().parent(), Some(d.path()));
        assert_eq!(fs::read(staged.path()).unwrap(), b"new");
        assert_eq!(fs::read(&f).unwrap(), b"old");
        drop(staged);
        assert_eq!(names(d.path()), ["active.kbd"]);
        assert_eq!(fs::read(&f).unwrap(), b"old");
        stage(&f, b"new").unwrap().commit().unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"new");
        assert_eq!(names(d.path()), ["active.kbd"]);
        assert_eq!(mode(&f), 0o600);
    }

    #[test]
    fn a_symlink_target_is_replaced_in_place_and_the_link_stays() {
        let d = TempDir::new();
        let real_dir = d.path().join("real");
        let link_dir = d.path().join("links");
        fs::create_dir(&real_dir).unwrap();
        fs::create_dir(&link_dir).unwrap();
        fs::write(real_dir.join("p.json"), "old").unwrap();
        symlink(real_dir.join("p.json"), link_dir.join("p.json")).unwrap();
        write_atomic(&link_dir.join("p.json"), b"new").unwrap();
        assert!(
            fs::symlink_metadata(link_dir.join("p.json"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(real_dir.join("p.json")).unwrap(), b"new");
        assert_eq!(names(&link_dir), ["p.json"]);
        assert_eq!(names(&real_dir), ["p.json"]);
        // a dangling link is an error and changes nothing
        symlink(d.path().join("nowhere"), link_dir.join("q.json")).unwrap();
        assert!(write_atomic(&link_dir.join("q.json"), b"x").is_err());
        assert_eq!(names(&link_dir), ["p.json", "q.json"]);
    }

    #[test]
    fn private_dirs_are_0700_and_a_wider_one_is_tightened() {
        let d = TempDir::new();
        let p = d.path().join("a/b");
        ensure_private_dir(&p).unwrap();
        assert_eq!(mode(&p), 0o700);
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        ensure_private_dir(&p).unwrap();
        assert_eq!(mode(&p), 0o700);
    }

    #[test]
    fn tmp_names_match_only_the_exact_shape() {
        assert_eq!(tmp_pid(".a.json.123.0.tmp"), Some(123));
        assert_eq!(tmp_pid(".x.1.2.tmp"), Some(1));
        for n in [
            ".keep.tmp",
            "a.json.1.0.tmp",
            ".a.json.x.0.tmp",
            ".a.1.y.tmp",
            "..1.2.tmp",
            ".a.1..tmp",
            ".a.json.1.0.tmp.bak",
            ".a.-1.0.tmp",
        ] {
            assert_eq!(tmp_pid(n), None, "{n}");
        }
    }

    #[test]
    fn stale_removal_takes_only_dead_old_temp_files() {
        let d = TempDir::new();
        let proc = TempDir::new();
        fs::create_dir(proc.path().join("42")).unwrap(); // pid 42 is alive
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let make = |n: &str, aged: bool| {
            let f = File::create(d.path().join(n)).unwrap();
            if aged {
                f.set_modified(old).unwrap();
            }
        };
        make(".a.json.41.0.tmp", true); // dead and old: removed
        make(".a.json.42.0.tmp", true); // pid alive: kept
        make(".a.json.43.0.tmp", false); // dead but young: kept
        make(".keep.tmp", true); // not our shape: kept
        make("a.json", true);
        remove_stale_tmp(d.path(), proc.path(), STALE_AGE).unwrap();
        assert_eq!(
            names(d.path()),
            [
                ".a.json.42.0.tmp",
                ".a.json.43.0.tmp",
                ".keep.tmp",
                "a.json"
            ]
        );
        remove_stale_tmp(d.path(), proc.path(), Duration::ZERO).unwrap();
        assert_eq!(names(d.path()), [".a.json.42.0.tmp", ".keep.tmp", "a.json"]);
    }
}
