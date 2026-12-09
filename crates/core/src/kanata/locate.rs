//! Finding the kanata binary to run and refusing one that is too old.
//!
//! The search is an ordered list of [`Candidate`] sources built from plain values (the `PATH` string and the home
//! directory), never from the process environment, so tests use temp dirs holding fake binaries. The order is the
//! binary the settings name (and only that one), then the bundled kanata, then `PATH` and `~/.cargo/bin`; the pinned
//! download joins later by adding a source to [`candidates`].
//!
//! Version: `kanata --version` prints `kanata 1.12.0`. The TCP `Hello` check of a running kanata is separate (#11).
//!
//! TCP server: upstream declares `--port` in `src/main_lib/args.rs` only under `#[cfg(feature = "tcp_server")]`, so
//! a build without the feature has no `--port` in `kanata --help`. That is how `tcp_server` is detected.

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{PINNED_VERSION, spawn_retrying};

/// A `major.minor.patch[-pre]` release number. A prerelease orders below its release (`1.12.0-prerelease-1 < 1.12.0`);
/// a build suffix (`+...`) is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// The text after `-`, if any.
    pub pre: Option<String>,
}

impl Version {
    /// The oldest kanata the app supports: the pinned tag.
    ///
    /// # Panics
    /// Never in practice: a test checks `PINNED_VERSION` parses.
    #[must_use]
    // why: PINNED_VERSION is a constant the tests parse, so the parse cannot fail in a build that passed them
    #[expect(
        clippy::expect_used,
        reason = "PINNED_VERSION is a constant the tests parse"
    )]
    pub fn minimum() -> Self {
        PINNED_VERSION
            .parse()
            .expect("PINNED_VERSION is a valid version")
    }

    /// Reads the version from the output of `kanata --version` (`kanata 1.12.0`): the first word must be `kanata`
    /// and the second a version.
    #[must_use]
    pub fn from_output(output: &str) -> Option<Self> {
        let mut words = output.split_whitespace();
        if words.next()? != "kanata" {
            return None;
        }
        words.next()?.parse().ok()
    }
}

impl std::str::FromStr for Version {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let s = s.split('+').next().unwrap_or(s);
        let (core, pre) = match s.split_once('-') {
            Some((core, pre)) => (core, Some(pre.to_owned())),
            None => (s, None),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u32>().map_err(|_| ()));
        let major = parts.next().ok_or(())??;
        let minor = parts.next().ok_or(())??;
        let patch = parts.next().ok_or(())??;
        if parts.next().is_some() {
            return Err(());
        }
        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let release =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        release.then_with(|| match (&self.pre, &other.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => a.cmp(b),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        match &self.pre {
            Some(pre) => write!(f, "-{pre}"),
            None => Ok(()),
        }
    }
}

/// Where a candidate came from; the UI can say "found on PATH".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Path,
    CargoBin,
    /// The binary the settings name.
    Setting,
    /// The kanata the package installs (ADR 0015), at a path the build fixes.
    Bundled,
}

/// One place a kanata binary may be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub origin: Origin,
    pub path: PathBuf,
}

/// The ordered places to look: the binary the settings name, the bundled one, every `PATH` entry, then
/// `~/.cargo/bin`. [`locate`] consults nothing after a `Setting` candidate: a binary the user chose is used or
/// reported, never replaced behind their back.
#[must_use]
pub fn candidates(
    path_var: &OsStr,
    home: Option<&Path>,
    setting: Option<&Path>,
    bundled: Option<&Path>,
) -> Vec<Candidate> {
    let chosen = setting.map(|path| Candidate {
        origin: Origin::Setting,
        path: path.to_owned(),
    });
    let bundled = bundled.map(|path| Candidate {
        origin: Origin::Bundled,
        path: path.to_owned(),
    });
    let on_path = std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| Candidate {
            origin: Origin::Path,
            path: dir.join("kanata"),
        });
    let cargo = home.map(|home| Candidate {
        origin: Origin::CargoBin,
        path: home.join(".cargo/bin/kanata"),
    });
    chosen
        .into_iter()
        .chain(bundled)
        .chain(on_path)
        .chain(cargo)
        .collect()
}

/// What the search found, for the UI to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// No candidate exists; `searched` lists every path looked at.
    NotFound { searched: Vec<PathBuf> },
    /// A usable kanata. `tcp_server` is false when it was built without the `tcp_server` feature.
    Found {
        path: PathBuf,
        version: Version,
        tcp_server: bool,
        /// Why the bundled kanata was passed over (missing, too old, broken) when this one is another; the UI
        /// reports the broken installation.
        bundled_problem: Option<BundledProblem>,
    },
    /// A kanata older than `minimum`.
    TooOld {
        path: PathBuf,
        version: Version,
        minimum: Version,
    },
    /// A binary that would not run, or printed something that is not a version.
    Broken { path: PathBuf, reason: String },
    /// The bundled kanata is unusable and nothing else is: a broken installation, to be reinstalled.
    BrokenInstall(BundledProblem),
}

/// Why the bundled kanata cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BundledProblem {
    /// The file is not there, or is not executable.
    Missing { path: PathBuf },
    TooOld {
        path: PathBuf,
        version: Version,
        minimum: Version,
    },
    /// It would not run, or printed something that is not a version; `reason` is the system's own.
    Broken { path: PathBuf, reason: String },
}

impl BundledProblem {
    /// The problem a search result for the bundled kanata is; `None` for a result that is no problem.
    fn of(result: Located) -> Option<Self> {
        match result {
            Located::TooOld {
                path,
                version,
                minimum,
            } => Some(Self::TooOld {
                path,
                version,
                minimum,
            }),
            Located::Broken { path, reason } => Some(Self::Broken { path, reason }),
            Located::NotFound { .. } | Located::Found { .. } | Located::BrokenInstall(_) => None,
        }
    }
}

/// How long `kanata --version` or `--help` may take before the binary counts as broken.
const RUN_TIMEOUT: Duration = Duration::from_secs(5);

/// Checks the candidates in order and returns the first usable kanata. When none is usable, the bundled kanata's
/// problem comes first and then the first other one (too old, broken), so a stale binary is reported rather than
/// hidden; with no binary at all, `NotFound`. A bundled kanata that is missing, too old or broken is a broken
/// installation: it is returned as `BrokenInstall`, or kept in `bundled_problem` when a later candidate is usable.
///
/// This blocks while it runs the candidates (up to a few seconds each): call it off the UI thread.
#[must_use]
pub fn locate(candidates: &[Candidate], minimum: &Version) -> Located {
    locate_with_timeout(candidates, minimum, RUN_TIMEOUT)
}

fn locate_with_timeout(candidates: &[Candidate], minimum: &Version, timeout: Duration) -> Located {
    let mut first_problem = None;
    let mut bundled_problem: Option<BundledProblem> = None;
    for candidate in candidates {
        let bundled = candidate.origin == Origin::Bundled;
        if !is_executable(&candidate.path) {
            if bundled {
                bundled_problem = Some(BundledProblem::Missing {
                    path: candidate.path.clone(),
                });
            } else if candidate.origin == Origin::Setting {
                return Located::NotFound {
                    searched: vec![candidate.path.clone()],
                };
            }
            continue;
        }
        let result = inspect(&candidate.path, minimum, timeout);
        if candidate.origin == Origin::Setting {
            return result;
        }
        match result {
            Located::Found {
                path,
                version,
                tcp_server,
                ..
            } => {
                return Located::Found {
                    path,
                    version,
                    tcp_server,
                    bundled_problem,
                };
            }
            problem if bundled => bundled_problem = BundledProblem::of(problem).or(bundled_problem),
            problem => {
                first_problem.get_or_insert(problem);
            }
        }
    }
    bundled_problem
        .map(Located::BrokenInstall)
        .or(first_problem)
        .unwrap_or_else(|| Located::NotFound {
            searched: candidates.iter().map(|c| c.path.clone()).collect(),
        })
}

/// A cheap filter on the mode bits. A file the user cannot run (wrong owner, no exec for them, noexec mount) passes
/// this and ends as `Broken` when spawning it fails.
fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn inspect(path: &Path, minimum: &Version, timeout: Duration) -> Located {
    let broken = |reason: String| Located::Broken {
        path: path.to_path_buf(),
        reason,
    };
    let version_out = match run(path, "--version", timeout) {
        Ok(out) => out,
        Err(reason) => return broken(reason),
    };
    let Some(version) = Version::from_output(&version_out) else {
        return broken(format!(
            "unexpected output from --version: {:?}",
            version_out.trim()
        ));
    };
    if version < *minimum {
        return Located::TooOld {
            path: path.to_path_buf(),
            version,
            minimum: minimum.clone(),
        };
    }
    match run(path, "--help", timeout) {
        Ok(help) => Located::Found {
            path: path.to_path_buf(),
            version,
            tcp_server: help.contains("--port"),
            bundled_problem: None,
        },
        Err(reason) => broken(reason),
    }
}

fn run(path: &Path, arg: &str, timeout: Duration) -> Result<String, String> {
    let mut child = spawn(path, arg).map_err(|e| format!("cannot run {arg}: {e}"))?;
    // why: read while the child runs, so output larger than the pipe buffer cannot stall it into the timeout
    let reader = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        })
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{arg} timed out"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("cannot wait for {arg}: {e}")),
        }
    };
    if !status.success() {
        return Err(format!("{arg} exited with {status}"));
    }
    let bytes = match reader {
        Some(handle) => handle
            .join()
            .map_err(|_| format!("cannot read {arg}: reader panicked"))?
            .map_err(|e| format!("cannot read {arg}: {e}"))?,
        None => Vec::new(),
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Starts `path arg` (see [`spawn_retrying`] on a busy binary).
fn spawn(path: &Path, arg: &str) -> std::io::Result<std::process::Child> {
    spawn_retrying(
        Command::new(path)
            .arg(arg)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const HELP_TCP: &str = "Options:\n  -c, --cfg <CFG>\n  -p, --port <PORT>\n";
    const HELP_NO_TCP: &str = "Options:\n  -c, --cfg <CFG>\n";

    /// A temp dir that holds fake binaries and is removed on drop.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "kanata-gui-locate-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// Installs a fake `kanata` at `rel` that answers `--version` and `--help` from data files next to it, so no
        /// text is interpolated into shell.
        fn fake(&self, rel: &str, version_out: &str, help: &str) -> PathBuf {
            let path = self.script(
                rel,
                "#!/bin/sh\ncase \"$1\" in\n--version) cat \"$0.version\" ;;\n--help) cat \"$0.help\" ;;\nesac\n",
                0o755,
            );
            for (ext, text) in [("version", version_out), ("help", help)] {
                let mut data = path.clone().into_os_string();
                data.push(format!(".{ext}"));
                fs::write(data, text).unwrap();
            }
            path
        }

        fn script(&self, rel: &str, body: &str, mode: u32) -> PathBuf {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, body).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn v(major: u32, minor: u32, patch: u32) -> Version {
        Version {
            major,
            minor,
            patch,
            pre: None,
        }
    }

    fn pre(major: u32, minor: u32, patch: u32, tag: &str) -> Version {
        Version {
            pre: Some(tag.to_owned()),
            ..v(major, minor, patch)
        }
    }

    fn search(dir: &Dir) -> Vec<Candidate> {
        let path = std::env::join_paths([dir.0.join("bin"), dir.0.join("other")]).unwrap();
        candidates(&path, Some(&dir.0.join("home")), None, None)
    }

    /// The default search plus a bundled kanata at `bundled/kanata` and, when given, a chosen one.
    fn search_with(dir: &Dir, setting: Option<&Path>) -> Vec<Candidate> {
        let path = std::env::join_paths([dir.0.join("bin")]).unwrap();
        let bundled = dir.0.join("bundled/kanata");
        candidates(&path, Some(&dir.0.join("home")), setting, Some(&bundled))
    }

    #[test]
    fn pinned_version_parses() {
        assert_eq!(Version::minimum().to_string(), PINNED_VERSION);
    }

    #[test]
    fn parses_version_output() {
        assert_eq!(Version::from_output("kanata 1.12.0\n"), Some(v(1, 12, 0)));
        assert_eq!(
            Version::from_output("kanata 1.11.0-prerelease-1"),
            Some(pre(1, 11, 0, "prerelease-1"))
        );
        assert_eq!(Version::from_output("other 1.12.0"), None);
        assert_eq!(Version::from_output("1.12.0"), None);
        assert_eq!(Version::from_output("kanata"), None);
        assert_eq!(Version::from_output("kanata 1.12"), None);
        assert_eq!(Version::from_output("garbage"), None);
    }

    #[test]
    fn versions_order_numerically() {
        assert!(v(1, 9, 0) < v(1, 12, 0));
        assert!(v(1, 12, 1) > v(1, 12, 0));
        assert!(v(2, 0, 0) > v(1, 99, 99));
        assert!(pre(1, 12, 0, "prerelease-1") < v(1, 12, 0));
        assert!(pre(1, 12, 0, "prerelease-1") > v(1, 11, 9));
    }

    #[test]
    fn prerelease_of_the_minimum_is_too_old() {
        let dir = Dir::new();
        dir.fake("bin/kanata", "kanata 1.12.0-prerelease-1", HELP_TCP);
        assert!(matches!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::TooOld { .. }
        ));
    }

    #[test]
    fn wrong_program_name_is_broken() {
        let dir = Dir::new();
        dir.fake("bin/kanata", "otherprog 1.12.0", HELP_TCP);
        assert!(matches!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::Broken { .. }
        ));
    }

    #[test]
    fn hanging_binary_times_out() {
        let dir = Dir::new();
        dir.script("bin/kanata", "#!/bin/sh\nexec sleep 30\n", 0o755);
        let Located::Broken { reason, .. } =
            locate_with_timeout(&search(&dir), &v(1, 12, 0), Duration::from_millis(200))
        else {
            panic!("expected Broken");
        };
        assert!(reason.contains("timed out"), "{reason}");
    }

    #[test]
    fn candidates_are_path_entries_then_cargo_bin() {
        let list = candidates(OsStr::new("/a::/b"), Some(Path::new("/home/u")), None, None);
        let paths: Vec<_> = list.iter().map(|c| c.path.to_str().unwrap()).collect();
        assert_eq!(
            paths,
            ["/a/kanata", "/b/kanata", "/home/u/.cargo/bin/kanata"]
        );
        assert_eq!(list[0].origin, Origin::Path);
        assert_eq!(list[2].origin, Origin::CargoBin);
        assert_eq!(candidates(OsStr::new(""), None, None, None), []);
    }

    #[test]
    fn candidates_are_setting_then_bundled_then_path() {
        let list = candidates(
            OsStr::new("/a"),
            Some(Path::new("/home/u")),
            Some(Path::new("/mine/kanata")),
            Some(Path::new("/usr/libexec/kanata-gui/kanata")),
        );
        let origins: Vec<_> = list.iter().map(|c| c.origin).collect();
        assert_eq!(
            origins,
            [
                Origin::Setting,
                Origin::Bundled,
                Origin::Path,
                Origin::CargoBin
            ]
        );
        assert_eq!(list[1].path, Path::new("/usr/libexec/kanata-gui/kanata"));
    }

    #[test]
    fn bundled_is_preferred_over_path() {
        let dir = Dir::new();
        dir.fake("bin/kanata", "kanata 1.13.0", HELP_TCP);
        let bundled = dir.fake("bundled/kanata", "kanata 1.12.0", HELP_TCP);
        assert_eq!(
            locate(&search_with(&dir, None), &v(1, 12, 0)),
            Located::Found {
                path: bundled,
                version: v(1, 12, 0),
                tcp_server: true,
                bundled_problem: None
            }
        );
    }

    #[test]
    fn the_users_choice_is_preferred_over_bundled() {
        let dir = Dir::new();
        dir.fake("bundled/kanata", "kanata 1.12.0", HELP_TCP);
        let mine = dir.fake("mine/kanata", "kanata 1.13.0", HELP_TCP);
        let Located::Found { path, .. } = locate(&search_with(&dir, Some(&mine)), &v(1, 12, 0))
        else {
            panic!("expected Found");
        };
        assert_eq!(path, mine);
    }

    #[test]
    fn a_broken_choice_is_not_replaced_by_bundled() {
        let dir = Dir::new();
        dir.fake("bundled/kanata", "kanata 1.12.0", HELP_TCP);
        let mine = dir.fake("mine/kanata", "kanata 1.10.0", HELP_TCP);
        assert!(matches!(
            locate(&search_with(&dir, Some(&mine)), &v(1, 12, 0)),
            Located::TooOld { .. }
        ));
        let gone = dir.0.join("gone/kanata");
        assert_eq!(
            locate(&search_with(&dir, Some(&gone)), &v(1, 12, 0)),
            Located::NotFound {
                searched: vec![gone]
            }
        );
    }

    #[test]
    fn missing_bundled_falls_back_to_path_and_is_reported() {
        let dir = Dir::new();
        let path = dir.fake("bin/kanata", "kanata 1.12.0", HELP_TCP);
        let Located::Found {
            path: found,
            bundled_problem,
            ..
        } = locate(&search_with(&dir, None), &v(1, 12, 0))
        else {
            panic!("expected Found");
        };
        assert_eq!(found, path);
        assert_eq!(
            bundled_problem,
            Some(BundledProblem::Missing {
                path: dir.0.join("bundled/kanata")
            })
        );
    }

    #[test]
    fn missing_bundled_and_nothing_else_is_a_broken_installation() {
        let dir = Dir::new();
        assert_eq!(
            locate(&search_with(&dir, None), &v(1, 12, 0)),
            Located::BrokenInstall(BundledProblem::Missing {
                path: dir.0.join("bundled/kanata")
            })
        );
    }

    #[test]
    fn too_old_bundled_is_a_broken_installation() {
        let dir = Dir::new();
        let bundled = dir.fake("bundled/kanata", "kanata 1.10.1", HELP_TCP);
        let too_old = Located::BrokenInstall(BundledProblem::TooOld {
            path: bundled,
            version: v(1, 10, 1),
            minimum: v(1, 12, 0),
        });
        assert_eq!(locate(&search_with(&dir, None), &v(1, 12, 0)), too_old);
        // An older one on PATH does not hide it.
        dir.fake("bin/kanata", "kanata 1.9.0", HELP_TCP);
        assert_eq!(locate(&search_with(&dir, None), &v(1, 12, 0)), too_old);
    }

    #[test]
    fn too_old_bundled_with_a_good_path_kanata_is_reported() {
        let dir = Dir::new();
        dir.fake("bundled/kanata", "kanata 1.10.1", HELP_TCP);
        let path = dir.fake("bin/kanata", "kanata 1.12.0", HELP_TCP);
        let Located::Found {
            path: found,
            bundled_problem,
            ..
        } = locate(&search_with(&dir, None), &v(1, 12, 0))
        else {
            panic!("expected Found");
        };
        assert_eq!(found, path);
        assert!(matches!(
            bundled_problem,
            Some(BundledProblem::TooOld { version, .. }) if version == v(1, 10, 1)
        ));
    }

    #[test]
    fn finds_kanata_on_path() {
        let dir = Dir::new();
        let path = dir.fake("bin/kanata", "kanata 1.12.0", HELP_TCP);
        assert_eq!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::Found {
                path,
                version: v(1, 12, 0),
                tcp_server: true,
                bundled_problem: None
            }
        );
    }

    #[test]
    fn finds_kanata_in_cargo_bin() {
        let dir = Dir::new();
        let path = dir.fake("home/.cargo/bin/kanata", "kanata 1.13.1", HELP_TCP);
        assert_eq!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::Found {
                path,
                version: v(1, 13, 1),
                tcp_server: true,
                bundled_problem: None
            }
        );
    }

    #[test]
    fn path_wins_over_cargo_bin() {
        let dir = Dir::new();
        dir.fake("home/.cargo/bin/kanata", "kanata 1.13.0", HELP_TCP);
        let path = dir.fake("other/kanata", "kanata 1.12.0", HELP_TCP);
        let Located::Found { path: found, .. } = locate(&search(&dir), &v(1, 12, 0)) else {
            panic!("expected Found");
        };
        assert_eq!(found, path);
    }

    #[test]
    fn not_found_lists_what_was_searched() {
        let dir = Dir::new();
        // A non-executable file and a directory named kanata do not count.
        dir.script("bin/kanata", "#!/bin/sh\n", 0o644);
        fs::create_dir_all(dir.0.join("other/kanata")).unwrap();
        let list = search(&dir);
        let Located::NotFound { searched } = locate(&list, &v(1, 12, 0)) else {
            panic!("expected NotFound");
        };
        assert_eq!(searched.len(), 3);
        assert_eq!(searched[0], dir.0.join("bin/kanata"));
    }

    #[test]
    fn too_old_is_refused() {
        let dir = Dir::new();
        let path = dir.fake("bin/kanata", "kanata 1.10.1", HELP_TCP);
        assert_eq!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::TooOld {
                path,
                version: v(1, 10, 1),
                minimum: v(1, 12, 0)
            }
        );
    }

    #[test]
    fn a_newer_binary_later_beats_an_old_one() {
        let dir = Dir::new();
        dir.fake("bin/kanata", "kanata 1.10.1", HELP_TCP);
        let path = dir.fake("home/.cargo/bin/kanata", "kanata 1.12.0", HELP_TCP);
        let Located::Found { path: found, .. } = locate(&search(&dir), &v(1, 12, 0)) else {
            panic!("expected Found");
        };
        assert_eq!(found, path);
    }

    #[test]
    fn build_without_tcp_server_is_reported() {
        let dir = Dir::new();
        let path = dir.fake("bin/kanata", "kanata 1.12.0", HELP_NO_TCP);
        assert_eq!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::Found {
                path,
                version: v(1, 12, 0),
                tcp_server: false,
                bundled_problem: None
            }
        );
    }

    #[test]
    fn failing_binary_is_broken() {
        let dir = Dir::new();
        let path = dir.script("bin/kanata", "#!/bin/sh\nexit 3\n", 0o755);
        let Located::Broken { path: p, reason } = locate(&search(&dir), &v(1, 12, 0)) else {
            panic!("expected Broken");
        };
        assert_eq!(p, path);
        assert!(reason.contains("--version"), "{reason}");
    }

    #[test]
    fn garbage_output_is_broken() {
        let dir = Dir::new();
        dir.fake("bin/kanata", "hello world", HELP_TCP);
        assert!(matches!(
            locate(&search(&dir), &v(1, 12, 0)),
            Located::Broken { .. }
        ));
    }
}
