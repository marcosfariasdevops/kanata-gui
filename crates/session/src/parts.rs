//! What the session runs on: the real system ([`Parts::system`]), or fakes in a test.

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::{
    AutostartSeam, Chain, GnomeSource, KdeSource, LayoutSource, NotifierSeam, ShortcutsSeam,
    SystemDefaultSource, TIMEOUT, TraySeam, system_seams,
};
use kanata_gui_core::about;
use kanata_gui_core::apply::{self, RunningConfig};
use kanata_gui_core::autostart::{Launch, Start};
use kanata_gui_core::conflict::{ProcFs, ProcessLister};
use kanata_gui_core::devices::{DeviceSource, ProcDevices};
use kanata_gui_core::kanata::locate::{BundledProblem, Located, Version, candidates, locate};
use kanata_gui_core::kanata::tcp::{KanataLink, TcpLink, Timing};
use kanata_gui_core::revert;
use kanata_gui_core::sandbox::{FLATPAK_INFO, Sandbox};
use kanata_gui_core::service::dbus::{BusAddress, DbusSystemd};
use kanata_gui_core::service::{UinputAccess, default_port, uinput_access};
use kanata_gui_core::settings::{Settings, Slot, State};
use kanata_gui_core::setup::{self, Outcome, Verb};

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
    /// `$XDG_CONFIG_HOME/autostart`: where the desktop reads what starts at login (#26).
    pub autostart: PathBuf,
    /// `$XDG_CONFIG_HOME/kanata`: kanata's own config directory, where a config of the user's own may be. In a Flatpak it
    /// is the sandbox's, which holds none.
    pub kanata_config: PathBuf,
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
            autostart: config.join("autostart"),
            kanata_config: config.join("kanata"),
            window: None,
            state: state.join(about::NAME),
        }
    }

    /// The same directories with the files every frontend shares, and the unit, in the host's: a Flatpak reaches them through
    /// `--filesystem=xdg-config/systemd:create`, `xdg-config/kanata-gui:create` and `~/.local/state/kanata-gui:create`, which are
    /// the host's `~/.config` and `~/.local/state`, and not the sandbox's own `XDG_CONFIG_HOME` and `XDG_STATE_HOME`, which point
    /// into `~/.var/app/<id>` ([ADR 0006](../../../docs/adr/0006-flatpak-sandbox.md),
    /// [ADR 0009](../../../docs/adr/0009-frontend-identity.md)). `host_config_home` and `host_state_home` are Flatpak's
    /// `HOST_XDG_CONFIG_HOME` and `HOST_XDG_STATE_HOME`; a missing or relative one falls back to `~/.config` and
    /// `~/.local/state`. The frontend's own window state stays where it was, in the sandbox.
    #[must_use]
    pub fn with_host_data(
        mut self,
        home: &Path,
        host_config_home: Option<PathBuf>,
        host_state_home: Option<PathBuf>,
    ) -> Self {
        let pick = |set: Option<PathBuf>, fallback: &str| {
            set.filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        let config = pick(host_config_home, ".config");
        self.units = config.join("systemd/user");
        self.config = config.join(about::NAME);
        self.state = pick(host_state_home, ".local/state").join(about::NAME);
        self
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
    /// What the app runs in; a Flatpak's unit runs the kanata of the Flatpak's files on the host.
    pub sandbox: Sandbox,
    /// Makes the link to kanata.
    pub connect: Connect,
    /// Finds the kanata binary to run, given the one the settings name, if any; called on a start, off the UI
    /// thread, since it runs the candidates.
    pub kanata: Find,
    /// Whether this login session can use /dev/uinput; read at start-up, on a start and after a run of the setup helper.
    pub uinput: Arc<dyn Fn() -> UinputAccess + Send + Sync>,
    /// Runs the setup helper and waits for it ([`setup::run`]); called off the UI thread, never in a Flatpak.
    pub setup: Arc<dyn Fn(Verb) -> Outcome + Send + Sync>,
    /// The running processes, where another kanata may be (#54).
    pub processes: Arc<dyn ProcessLister + Send + Sync>,
    /// The machine's keyboards, which the preset's settings page lists (#31).
    pub keyboards: Arc<dyn DeviceSource + Send + Sync>,
    /// The config file the kanata process with this pid was started with, when that can be read (not in a Flatpak,
    /// whose pids are not the host's).
    pub running_config: Arc<dyn Fn(u32) -> RunningConfig + Send + Sync>,
    /// The user's id, which tells their processes from someone else's.
    pub uid: u32,
    pub dirs: Dirs,
    /// The user's home directory, which the diagnostic report writes as `~`; empty for none.
    pub home: PathBuf,
    /// The active keyboard layout; read on every poll.
    pub layout: Arc<dyn LayoutSource>,
    /// The TCP port kanata listens on, on 127.0.0.1, while the settings name none.
    pub default_port: u16,
    /// How often the layout is asked for and a link that ended is made again.
    pub tick: Duration,
    /// How often the unit is read while the watch on it says nothing, and the clock when there is no watch.
    pub safety: Duration,
    /// How long a start waits for kanata to report its layer.
    pub wait: Duration,
    /// `kanata-gui-ctl`, which the revert timer runs ([ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)).
    pub ctl: PathBuf,
    /// The time on `CLOCK_MONOTONIC`, the clock of the revert timer's next elapse.
    pub monotonic: Arc<dyn Fn() -> Duration + Send + Sync>,
    /// How many journal lines a failed unit carries.
    pub journal_lines: usize,
    /// How long kanata runs on, after a failure, before the next failure is a new burst and the notification of the last
    /// one goes.
    pub calm: Duration,
    /// How long after a notification that was not shown the next try is made, while the unit is still failed.
    pub retry: Duration,
    /// The tray ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)) and the channel its clicks come on; `None`
    /// where the desktop serves none (no session bus). The seam shows nothing unless this app owns the background name
    /// ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)).
    pub tray: Option<TraySeam>,
    /// The notifier for a failed kanata ([ADR 0020](../../../docs/adr/0020-tray-and-desktop-seams.md)) and the channel its
    /// answers come on; `None` where the desktop serves none. Like the tray it speaks only as the owner of the background
    /// name.
    pub notifier: Option<NotifierSeam>,
    /// Starting the app at login and the channel the portal's answers come on (ADR 0020); `None` for a frontend that
    /// does not offer it.
    pub autostart: Option<AutostartSeam>,
    /// The global shortcuts and the channel their presses come on (ADR 0020); `None` where the desktop serves none (no
    /// session bus), and so where there is no tray: only the owner of the background name registers them.
    pub shortcuts: Option<ShortcutsSeam>,
    /// What an autostarted run is: the frontend's command with `--autostart`.
    pub launch: Launch,
    /// How this run was started: `--autostart` and `--minimized` start with the tray only when there is a tray host.
    pub start: Start,
}

/// The tick of a real session.
pub const TICK: Duration = Duration::from_secs(1);
/// How often a real session reads the unit although nothing was announced.
pub const SAFETY: Duration = Duration::from_secs(30);
/// How long a real start waits for kanata.
pub const WAIT: Duration = Duration::from_secs(15);
/// The journal lines a real failed unit carries.
pub const JOURNAL_LINES: usize = 10;
/// How long a real kanata runs on after a failure before the burst of failures is over.
pub const CALM: Duration = Duration::from_secs(30);
/// How long a real session waits before it tries a notification again.
pub const RETRY: Duration = Duration::from_secs(5);

impl Parts<DbusSystemd> {
    /// The user manager over D-Bus, a real TCP link, the chosen kanata, the bundled one (`BUNDLED_KANATA`) or the one on `PATH` or in `~/.cargo/bin`, the user's XDG directories
    /// and default port, for the frontend whose binary is `frontend` (its window's directory and the command an autostarted
    /// run executes) and whose app id is `app_id` (its autostart file). The port, the binary and the layout come from the
    /// settings, and the flags of the run from the program's arguments.
    #[must_use]
    pub fn system(frontend: &str, app_id: &str) -> Self {
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let dirs = Dirs::xdg(
            &home,
            env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            env::var_os("XDG_STATE_HOME").map(PathBuf::from),
        )
        .with_window(frontend);
        let sandbox = Sandbox::detect(fs::read_to_string(FLATPAK_INFO).ok().as_deref());
        let dirs = if sandbox.is_flatpak() {
            dirs.with_host_data(
                &home,
                env::var_os("HOST_XDG_CONFIG_HOME").map(PathBuf::from),
                env::var_os("HOST_XDG_STATE_HOME").map(PathBuf::from),
            )
        } else {
            dirs
        };
        let proc_status = fs::read_to_string("/proc/self/status").unwrap_or_default();
        let home_dir = home.clone();
        let layout = system_layout(&sandbox, &dirs);
        let ctl = sandbox.ctl_path();
        let in_sandbox = sandbox.is_flatpak();
        // why: the Background portal cannot be asked what it holds, so the last answer it gave is kept in state.toml
        let remembered = Slot::<State>::open(&dirs.state).value().autostart;
        let autostart = AutostartSeam::system(
            &sandbox,
            &BusAddress::Session,
            &dirs.autostart,
            app_id,
            remembered,
        );
        let (tray, notifier, shortcuts) = system_seams(&BusAddress::Session, app_id);
        Self {
            systemd: DbusSystemd::new(sandbox.clone()),
            sandbox,
            connect: Arc::new(|port| {
                Box::new(TcpLink::connect(
                    SocketAddr::from(([127, 0, 0, 1], port)),
                    Timing::default(),
                ))
            }),
            kanata: system_kanata(home_dir.clone()),
            uinput: Arc::new(system_uinput),
            setup: Arc::new(setup::run),
            processes: Arc::new(ProcFs::new(PathBuf::from("/proc"))),
            keyboards: Arc::new(ProcDevices::system()),
            running_config: Arc::new(move |pid| {
                // a Flatpak's pids are its own namespace's, not the host's
                if in_sandbox {
                    RunningConfig::Unknown
                } else {
                    apply::running_config(Path::new("/proc"), pid)
                }
            }),
            uid: uid(&proc_status),
            dirs,
            home,
            layout,
            default_port: default_port(uid(&proc_status)),
            tick: TICK,
            safety: SAFETY,
            wait: WAIT,
            ctl,
            monotonic: Arc::new(revert::monotonic_now),
            journal_lines: JOURNAL_LINES,
            calm: CALM,
            retry: RETRY,
            tray,
            notifier,
            autostart: Some(autostart),
            shortcuts,
            launch: Launch {
                program: launch_program(in_sandbox, frontend),
            },
            start: Start::from_args(env::args().skip(1)),
        }
    }
}

/// The command the desktop runs at login: natively this executable's absolute path, so a launcher with a thin `PATH` finds it
/// (`frontend`, found on `PATH`, when the path cannot be had); in a Flatpak the portal wraps the command, so the binary's name.
fn launch_program(in_sandbox: bool, frontend: &str) -> String {
    if in_sandbox {
        return frontend.to_owned();
    }
    env::current_exe()
        .ok()
        .filter(|path| path.is_absolute())
        .and_then(|path| path.to_str().map(str::to_owned))
        .unwrap_or_else(|| frontend.to_owned())
}

/// What `<frontend> --version` prints: the frontend and the app's version, then the kanata a start would run (the one the
/// settings name, else the bundled one, else the one on `PATH` or in `~/.cargo/bin`) with its version and path, or why
/// there is none. It runs the candidates, as a start does; the package's try reads it (`scripts/package/try.sh`).
/// It starts nothing else of [`Parts::system`] (no bus, no layout source).
#[must_use]
pub fn version(frontend: &str) -> String {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    let dirs = Dirs::xdg(
        &home,
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        env::var_os("XDG_STATE_HOME").map(PathBuf::from),
    );
    // why: the settings are the shared ones, the host's in a Flatpak, as in `Parts::system`
    let dirs = if Sandbox::detect(fs::read_to_string(FLATPAK_INFO).ok().as_deref()).is_flatpak() {
        dirs.with_host_data(
            &home,
            env::var_os("HOST_XDG_CONFIG_HOME").map(PathBuf::from),
            env::var_os("HOST_XDG_STATE_HOME").map(PathBuf::from),
        )
    } else {
        dirs
    };
    let settings = Slot::<Settings>::open(&dirs.config);
    let located = system_kanata(home)(settings.value().kanata.as_deref());
    version_text(frontend, about::VERSION, &located)
}

/// The kanata the settings name, else the bundled one ([`BUNDLED_KANATA`]), else the one on `PATH` or in
/// `~/.cargo/bin` of the user whose home is `home`.
fn system_kanata(home: PathBuf) -> Find {
    Arc::new(move |chosen| {
        let found = candidates(
            &env::var_os("PATH").unwrap_or_default(),
            Some(&home),
            chosen,
            Some(Path::new(BUNDLED_KANATA)),
        );
        locate(&found, &Version::minimum())
    })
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
                Some(problem) => format!("{line}bundled kanata: {}\n", bundled_text(problem)),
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
        Located::BrokenInstall(problem) => format!("bundled kanata: {}\n", bundled_text(problem)),
    };
    format!("{frontend} {app}\n{kanata}")
}

/// Why the bundled kanata was not used, after its path.
fn bundled_text(problem: &BundledProblem) -> String {
    match problem {
        BundledProblem::Missing { path } => format!("{}: missing", path.display()),
        BundledProblem::TooOld {
            path,
            version,
            minimum,
        } => format!("{} {version}: older than {minimum}", path.display()),
        BundledProblem::Broken { path, reason } => format!("{}: {reason}", path.display()),
    }
}

/// The sources of the active layout, in the order of ADR 0013: KDE, GNOME, then the system's default, which a Flatpak has
/// no permission to ask. Each follows its bus on a thread of its own; the first reads have at most [`TIMEOUT`] together
/// to end, so the first poll has an answer to give.
fn system_layout(sandbox: &Sandbox, dirs: &Dirs) -> Arc<dyn LayoutSource> {
    // the units' directory is `<host config>/systemd/user`, and kxkbrc is in the host config ([ADR 0006](../../../docs/adr/0006-flatpak-sandbox.md))
    let kxkbrc = dirs
        .units
        .ancestors()
        .nth(2)
        .map_or_else(|| PathBuf::from("kxkbrc"), |config| config.join("kxkbrc"));
    let kde = Arc::new(KdeSource::new(kxkbrc));
    let gnome = Arc::new(GnomeSource::new());
    let system = (!sandbox.is_flatpak()).then(|| Arc::new(SystemDefaultSource::new()));
    kde.settle(TIMEOUT);
    gnome.settle(TIMEOUT);
    let mut sources: Vec<Box<dyn LayoutSource>> = vec![Box::new(kde), Box::new(gnome)];
    if let Some(system) = system {
        system.settle(TIMEOUT);
        sources.push(Box::new(system));
    }
    Arc::new(Chain(sources))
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
            bundled_problem: Some(BundledProblem::Missing {
                path: "/b/kanata".into(),
            }),
        };
        assert_eq!(
            version_text("kanata-gui-kde", "0.1.0", &found),
            "kanata-gui-kde 0.1.0\nkanata 1.12.0 /usr/bin/kanata\nbundled kanata: /b/kanata: missing\n"
        );
        let broken = Located::BrokenInstall(BundledProblem::TooOld {
            path: "/b/kanata".into(),
            version: version_of("kanata 1.0.0"),
            minimum: version_of("kanata 1.12.0"),
        });
        assert_eq!(
            version_text("f", "1", &broken),
            "f 1\nbundled kanata: /b/kanata 1.0.0: older than 1.12.0\n"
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
    fn a_flatpak_writes_its_unit_to_the_hosts_config() {
        let home = Path::new("/home/u");
        let sandbox_config = Some("/home/u/.var/app/x/config".into());
        let d = Dirs::xdg(home, sandbox_config.clone(), None);
        assert_eq!(d.units, Path::new("/home/u/.var/app/x/config/systemd/user"));
        let d = d.with_host_data(
            home,
            Some("/home/u/.cfg".into()),
            Some("/home/u/.st".into()),
        );
        assert_eq!(d.units, Path::new("/home/u/.cfg/systemd/user"));
        assert_eq!(d.config, Path::new("/home/u/.cfg/kanata-gui"));
        assert_eq!(d.state, Path::new("/home/u/.st/kanata-gui"));
        let d = Dirs::xdg(
            home,
            sandbox_config,
            Some("/home/u/.var/app/x/.local/state".into()),
        )
        .with_window("kanata-gui-kde")
        .with_host_data(home, None, None);
        assert_eq!(d.units, Path::new("/home/u/.config/systemd/user"));
        // the data every frontend shares is the host's (ADR 0009), whatever the sandbox's variables say
        assert_eq!(d.config, Path::new("/home/u/.config/kanata-gui"));
        assert_eq!(d.state, Path::new("/home/u/.local/state/kanata-gui"));
        // the frontend's own window state stays in the sandbox
        assert_eq!(
            d.window,
            Some(Path::new("/home/u/.var/app/x/.local/state/kanata-gui-kde").to_path_buf())
        );
    }

    #[test]
    fn uid_is_the_real_uid() {
        assert_eq!(uid("Name:\tx\nUid:\t1000\t1000\t1000\t1000\n"), 1000);
        assert_eq!(uid(""), 0);
    }
}
