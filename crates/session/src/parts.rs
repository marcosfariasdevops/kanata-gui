//! What the session runs on: the real system ([`Parts::system`]), or fakes in a test.

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::{Chain, LayoutSource};
use kanata_gui_core::about;
use kanata_gui_core::kanata::locate::{Located, Version, candidates, locate};
use kanata_gui_core::kanata::tcp::{KanataLink, TcpLink, Timing};
use kanata_gui_core::service::systemctl::Systemctl;
use kanata_gui_core::service::{UinputAccess, default_port, uinput_access};
use kanata_gui_core::settings::{Settings, Slot};

/// Where the package installs the bundled kanata ([ADR 0015](../../../docs/adr/0015-packaging.md)). A build for
/// another prefix, or a Flatpak, sets `KANATA_GUI_BUNDLED_KANATA` when it compiles this crate.
pub const BUNDLED_KANATA: &str = match option_env!("KANATA_GUI_BUNDLED_KANATA") {
    Some(path) => path,
    None => "/usr/libexec/kanata-gui/kanata",
};

/// Finds the kanata binary to run, given the one the settings name, if any.
pub type Find = Arc<dyn Fn(Option<&Path>) -> Located + Send + Sync>;

/// Makes a link to kanata's TCP server on a port of 127.0.0.1.
pub type Connect = Arc<dyn Fn(u16) -> Box<dyn KanataLink + Send> + Send + Sync>;

/// Where the app's files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dirs {
    /// `$XDG_CONFIG_HOME/kanata-gui`: the preset store and `settings.toml`.
    pub config: PathBuf,
    /// `$XDG_CONFIG_HOME/systemd/user`: the unit.
    pub units: PathBuf,
    /// `$XDG_STATE_HOME/kanata-gui`: active.kbd and `state.toml`.
    pub state: PathBuf,
    /// `$XDG_STATE_HOME/<frontend>`: the frontend's own `state.toml`, its window ([ADR 0009](../../../docs/adr/0009-frontend-identity.md));
    /// `None` for a frontend that keeps no window, whose size is then never read nor written.
    pub window: Option<PathBuf>,
}

impl Dirs {
    /// The XDG directories of the user whose home is `home`, given the values of `XDG_CONFIG_HOME` and
    /// `XDG_STATE_HOME` (an empty or missing one falls back to its default). kanata's data is shared between the
    /// frontends ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)), so the name is the app's, not a frontend's.
    #[must_use]
    pub fn xdg(home: &Path, config_home: Option<PathBuf>, state_home: Option<PathBuf>) -> Self {
        let pick = |set: Option<PathBuf>, fallback: &str| {
            set.filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        let config = pick(config_home, ".config");
        let state = pick(state_home, ".local/state");
        Self {
            config: config.join(about::NAME),
            units: config.join("systemd/user"),
            window: None,
            state: state.join(about::NAME),
        }
    }

    /// The same directories, and the window state of the frontend whose binary is `frontend` (`kanata-gui-kde`) in its
    /// own directory beside the shared state one.
    #[must_use]
    pub fn with_window(mut self, frontend: &str) -> Self {
        self.window = self.state.parent().map(|base| base.join(frontend));
        self
    }
}

/// What the session is given, and what a test replaces.
pub struct Parts<S> {
    /// The user's systemd.
    pub systemd: S,
    /// Makes the link to kanata.
    pub connect: Connect,
    /// Finds the kanata binary to run, given the one the settings name, if any; called on a start, off the UI
    /// thread, since it runs the candidates.
    pub kanata: Find,
    /// Whether this login session can use /dev/uinput; read on a start.
    pub uinput: Arc<dyn Fn() -> UinputAccess + Send + Sync>,
    pub dirs: Dirs,
    /// The active keyboard layout; read on every poll.
    pub layout: Arc<dyn LayoutSource>,
    /// The TCP port kanata listens on, on 127.0.0.1, while the settings name none.
    pub default_port: u16,
    /// How often the unit is polled.
    pub tick: Duration,
    /// How long a start waits for kanata to report its layer.
    pub wait: Duration,
    /// How many journal lines a failed unit carries.
    pub journal_lines: usize,
}

/// The poll of a real session.
pub const TICK: Duration = Duration::from_secs(1);
/// How long a real start waits for kanata.
pub const WAIT: Duration = Duration::from_secs(15);
/// The journal lines a real failed unit carries.
pub const JOURNAL_LINES: usize = 10;

impl Parts<Systemctl> {
    /// `systemctl --user`, a real TCP link, the chosen kanata, the bundled one ([`BUNDLED_KANATA`]) or the one on `PATH` or in `~/.cargo/bin`, the user's XDG directories
    /// and default port, for the frontend whose binary is `frontend` (its window's directory). The port, the binary and
    /// the layout come from the settings.
    #[must_use]
    pub fn system(frontend: &str) -> Self {
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let dirs = Dirs::xdg(
            &home,
            env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            env::var_os("XDG_STATE_HOME").map(PathBuf::from),
        )
        .with_window(frontend);
        let proc_status = fs::read_to_string("/proc/self/status").unwrap_or_default();
        Self {
            systemd: Systemctl::default(),
            connect: Arc::new(|port| {
                Box::new(TcpLink::connect(
                    SocketAddr::from(([127, 0, 0, 1], port)),
                    Timing::default(),
                ))
            }),
            kanata: Arc::new(move |chosen| {
                let found = candidates(
                    &env::var_os("PATH").unwrap_or_default(),
                    Some(&home),
                    chosen,
                    Some(Path::new(BUNDLED_KANATA)),
                );
                locate(&found, &Version::minimum())
            }),
            uinput: Arc::new(system_uinput),
            dirs,
            // why: the D-Bus sources of ADR 0013 are not written yet (#126), so the labels follow core's fallback
            layout: Arc::new(Chain(Vec::new())),
            default_port: default_port(uid(&proc_status)),
            tick: TICK,
            wait: WAIT,
            journal_lines: JOURNAL_LINES,
        }
    }
}

/// What `<frontend> --version` prints: the frontend and the app's version, then the kanata a start would run (the one the
/// settings name, else the bundled one, else the one on `PATH` or in `~/.cargo/bin`) with its version and path, or why
/// there is none. It runs the candidates, as a start does; the package's try reads it (`scripts/package/try.sh`).
#[must_use]
pub fn version(frontend: &str) -> String {
    let parts = Parts::system(frontend);
    let settings = Slot::<Settings>::open(&parts.dirs.config);
    let located = (parts.kanata)(settings.value().kanata.as_deref());
    version_text(frontend, about::VERSION, &located)
}

/// The lines of [`version`], one per line and each ending in a newline: `<frontend> <version>`, then
/// `kanata <version> <path>` for a usable kanata (and `bundled kanata: <problem>` when the bundled one was passed
/// over), or `kanata: <problem>`.
fn version_text(frontend: &str, app: &str, located: &Located) -> String {
    let kanata = match located {
        Located::Found {
            path,
            version,
            bundled_problem,
            ..
        } => {
            let line = format!("kanata {version} {}\n", path.display());
            match bundled_problem {
                Some(problem) => format!("{line}bundled kanata: {problem}\n"),
                None => line,
            }
        }
        Located::NotFound { searched } => {
            let searched: Vec<String> = searched.iter().map(|p| p.display().to_string()).collect();
            format!("kanata: none found in {}\n", searched.join(", "))
        }
        Located::TooOld {
            path,
            version,
            minimum,
        } => format!(
            "kanata {version} {}: older than {minimum}\n",
            path.display()
        ),
        Located::Broken { path, reason } => format!("kanata: {}: {reason}\n", path.display()),
    };
    format!("{frontend} {app}\n{kanata}")
}

fn uid(proc_status: &str) -> u32 {
    proc_status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|u| u.parse().ok())
        .unwrap_or(0)
}

fn system_uinput() -> UinputAccess {
    let Ok(device) = fs::metadata("/dev/uinput") else {
        return UinputAccess::NotMember;
    };
    uinput_access(
        device.gid(),
        &env::var("USER").unwrap_or_default(),
        &fs::read_to_string("/proc/self/status").unwrap_or_default(),
        &fs::read_to_string("/etc/group").unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_dirs_fall_back_to_the_home_and_ignore_relative_values() {
        let home = Path::new("/home/u");
        let d = Dirs::xdg(home, None, Some("rel".into()));
        assert_eq!(d.config, Path::new("/home/u/.config/kanata-gui"));
        assert_eq!(d.units, Path::new("/home/u/.config/systemd/user"));
        assert_eq!(d.state, Path::new("/home/u/.local/state/kanata-gui"));
        let d = Dirs::xdg(home, Some("/c".into()), Some("/s".into()));
        assert_eq!(d.config, Path::new("/c/kanata-gui"));
        assert_eq!(d.state, Path::new("/s/kanata-gui"));
        assert_eq!(d.window, None);
        let d = d.with_window("kanata-gui-kde");
        assert_eq!(d.window.as_deref(), Some(Path::new("/s/kanata-gui-kde")));
    }

    fn version_of(text: &str) -> Version {
        Version::from_output(text).expect("a version")
    }

    #[test]
    fn version_names_the_frontend_and_the_located_kanata() {
        let found = Located::Found {
            path: BUNDLED_KANATA.into(),
            version: version_of("kanata 1.12.0"),
            tcp_server: true,
            bundled_problem: None,
        };
        assert_eq!(
            version_text("kanata-gui-kde", "0.1.0", &found),
            format!("kanata-gui-kde 0.1.0\nkanata 1.12.0 {BUNDLED_KANATA}\n")
        );
    }

    #[test]
    fn version_reports_a_passed_over_bundled_kanata() {
        let found = Located::Found {
            path: "/usr/bin/kanata".into(),
            version: version_of("kanata 1.12.0"),
            tcp_server: true,
            bundled_problem: Some("the bundled kanata is missing".to_owned()),
        };
        assert_eq!(
            version_text("kanata-gui-kde", "0.1.0", &found),
            "kanata-gui-kde 0.1.0\nkanata 1.12.0 /usr/bin/kanata\nbundled kanata: the bundled kanata is missing\n"
        );
    }

    #[test]
    fn version_says_why_there_is_no_kanata() {
        let none = Located::NotFound {
            searched: vec!["/a/kanata".into(), "/b/kanata".into()],
        };
        assert_eq!(
            version_text("f", "1", &none),
            "f 1\nkanata: none found in /a/kanata, /b/kanata\n"
        );
        let old = Located::TooOld {
            path: "/a/kanata".into(),
            version: version_of("kanata 1.0.0"),
            minimum: version_of("kanata 1.12.0"),
        };
        assert_eq!(
            version_text("f", "1", &old),
            "f 1\nkanata 1.0.0 /a/kanata: older than 1.12.0\n"
        );
        let broken = Located::Broken {
            path: "/a/kanata".into(),
            reason: "exit 1".to_owned(),
        };
        assert_eq!(
            version_text("f", "1", &broken),
            "f 1\nkanata: /a/kanata: exit 1\n"
        );
    }

    #[test]
    fn uid_is_the_real_uid() {
        assert_eq!(uid("Name:\tx\nUid:\t1000\t1000\t1000\t1000\n"), 1000);
        assert_eq!(uid(""), 0);
    }
}
