//! The kanata systemd user unit: writing it, starting and stopping it, and reading its state.
//!
//! systemd is driven through the `systemctl` and `journalctl` CLIs behind the [`Systemd`] trait ([ADR 0003](../../../docs/adr/0003-drive-kanata.md));
//! tests use a fake. Paths, the port and the uinput facts come in as values; nothing here reads the environment.
//! Decisions beyond ADR 0003 are in [ADR 0009](../../../docs/adr/0009-user-unit-and-foreign-kanata.md).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub mod systemctl;
pub mod uinput;
pub mod unit;

#[cfg(test)]
pub(crate) mod fake;

pub use uinput::{UinputAccess, uinput_access};
pub use unit::{UNIT_NAME, UnitSpec, default_port, unit_text};

/// Whose systemd instance a call goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// `systemctl --user`.
    User,
    /// The system instance; the app only reads it.
    System,
}

/// A `systemctl` verb on one unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    ResetFailed,
}

/// A failed `systemctl` or `journalctl` call: the program's own message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemdError(pub String);

impl fmt::Display for SystemdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SystemdError {}

/// What `systemctl show` says about a unit, as the raw strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitProperties {
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub result: String,
    pub main_pid: u32,
    pub unit_file_state: String,
    /// The raw `ExecStart` value, `{ path=... ; argv[]=... ; ... }`.
    pub exec_start: String,
}

impl UnitProperties {
    /// Parses the `Key=Value` lines of `systemctl show`; a missing key stays empty.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut p = Self {
            load_state: String::new(),
            active_state: String::new(),
            sub_state: String::new(),
            result: String::new(),
            main_pid: 0,
            unit_file_state: String::new(),
            exec_start: String::new(),
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.to_owned();
            match key {
                "LoadState" => p.load_state = value,
                "ActiveState" => p.active_state = value,
                "SubState" => p.sub_state = value,
                "Result" => p.result = value,
                "MainPID" => p.main_pid = value.parse().unwrap_or(0),
                "UnitFileState" => p.unit_file_state = value,
                "ExecStart" => p.exec_start = value,
                _ => {}
            }
        }
        p
    }
}

/// systemd as the app uses it. [`systemctl::Systemctl`] is the real one.
pub trait Systemd {
    /// `daemon-reload`.
    ///
    /// # Errors
    /// The program's message.
    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError>;
    /// Runs one verb on a unit.
    ///
    /// # Errors
    /// The program's message, for example when a start job fails.
    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError>;
    /// The unit's properties. An unknown unit is not an error: its `load_state` is `not-found`.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError>;
    /// The names of the service units systemd has loaded.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    fn list_services(&self, scope: Scope) -> Result<Vec<String>, SystemdError>;
    /// The last `lines` journal lines of a user unit.
    ///
    /// # Errors
    /// The program's message.
    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError>;
}

impl<T: Systemd + ?Sized> Systemd for &T {
    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        (**self).daemon_reload(scope)
    }
    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        (**self).action(scope, action, unit)
    }
    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        (**self).properties(scope, unit)
    }
    fn list_services(&self, scope: Scope) -> Result<Vec<String>, SystemdError> {
        (**self).list_services(scope)
    }
    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        (**self).journal(unit, lines)
    }
}

/// What the UI shows about our unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// There is no unit file loaded.
    NotInstalled,
    /// Starting, or waiting to be restarted after a failure.
    Starting,
    Running,
    /// Inactive: never started, stopped by the user, or ended by the emergency exit (LCtrl+Space+Esc raises
    /// SIGTERM, which systemd counts as a clean stop, ADR 0003). Not a failure.
    Stopped,
    /// The unit is in the `failed` state.
    Failed {
        /// A sentence for the user.
        reason: String,
        /// systemd stopped retrying: the start limit was hit.
        start_limit_hit: bool,
    },
}

impl Status {
    /// Maps `ActiveState`, `SubState` and `Result` into the enum.
    #[must_use]
    pub fn from_properties(p: &UnitProperties) -> Self {
        if p.load_state == "not-found" {
            return Self::NotInstalled;
        }
        match p.active_state.as_str() {
            "active" | "reloading" => Self::Running,
            "activating" => Self::Starting,
            "failed" => Self::Failed {
                reason: failure_reason(&p.result),
                start_limit_hit: p.result == "start-limit-hit",
            },
            _ => Self::Stopped,
        }
    }
}

fn failure_reason(result: &str) -> String {
    match result {
        "start-limit-hit" => "kanata failed repeatedly and systemd stopped restarting it",
        "exit-code" => "kanata exited with an error",
        "signal" | "core-dump" => "kanata was killed by a signal",
        "timeout" => "kanata did not become ready in time",
        "resources" => "systemd could not start kanata (resources)",
        _ => "kanata failed",
    }
    .to_owned()
}

/// Why a unit operation failed.
#[derive(Debug)]
pub enum ServiceError {
    /// Writing the unit file.
    Io(io::Error),
    /// A systemd call failed.
    Systemd(SystemdError),
    /// The user is in the uinput group but this session predates it: nothing was started.
    LogOutAndBackIn { group: String },
    /// The start job failed; the unit's state and the last journal lines say why.
    StartFailed {
        message: String,
        status: Status,
        journal: Vec<String>,
    },
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot write the unit file: {e}"),
            Self::Systemd(e) => e.fmt(f),
            Self::LogOutAndBackIn { group } => write!(
                f,
                "you were added to the {group} group, but this session started before that: log out and back in, then start kanata"
            ),
            Self::StartFailed { message, .. } => write!(f, "kanata did not start: {message}"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<io::Error> for ServiceError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<SystemdError> for ServiceError {
    fn from(e: SystemdError) -> Self {
        Self::Systemd(e)
    }
}

/// How many journal lines a failed start carries.
const FAILURE_JOURNAL_LINES: usize = 10;

/// Our unit: the file in `unit_dir` and the systemd calls on it.
pub struct Service<S> {
    systemd: S,
    unit_dir: PathBuf,
}

impl<S: Systemd> Service<S> {
    /// `unit_dir` is `<config dir>/systemd/user`, resolved by the caller.
    pub fn new(systemd: S, unit_dir: PathBuf) -> Self {
        Self { systemd, unit_dir }
    }

    /// Where the unit file lives.
    #[must_use]
    pub fn unit_path(&self) -> PathBuf {
        self.unit_dir.join(UNIT_NAME)
    }

    /// Writes the unit file when it differs from `spec` (atomically) and runs `daemon-reload` after a write.
    /// Returns whether it wrote.
    ///
    /// # Errors
    /// An invalid path, a write error or a failed reload.
    pub fn install(&self, spec: &UnitSpec) -> Result<bool, ServiceError> {
        let text = unit_text(spec)?;
        if fs::read_to_string(self.unit_path()).is_ok_and(|old| old == text) {
            return Ok(false);
        }
        unit::write_atomic(&self.unit_dir, UNIT_NAME, &text)?;
        self.systemd.daemon_reload(Scope::User)?;
        Ok(true)
    }

    /// The unit's state.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn status(&self) -> Result<Status, ServiceError> {
        Ok(Status::from_properties(
            &self.systemd.properties(Scope::User, UNIT_NAME)?,
        ))
    }

    /// The pid of kanata, 0 when none runs.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn main_pid(&self) -> Result<u32, ServiceError> {
        Ok(self.systemd.properties(Scope::User, UNIT_NAME)?.main_pid)
    }

    /// Whether the unit starts at login.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn is_enabled(&self) -> Result<bool, ServiceError> {
        Ok(self
            .systemd
            .properties(Scope::User, UNIT_NAME)?
            .unit_file_state
            == "enabled")
    }

    /// The last `lines` journal lines.
    ///
    /// # Errors
    /// The journal program's message.
    pub fn journal(&self, lines: usize) -> Result<Vec<String>, ServiceError> {
        Ok(self.systemd.journal(UNIT_NAME, lines)?)
    }

    fn start_job(&self, action: Action) -> Result<(), ServiceError> {
        if matches!(self.status()?, Status::Failed { .. }) {
            // after the start limit systemd refuses to start the unit until the failed state is cleared
            self.systemd
                .action(Scope::User, Action::ResetFailed, UNIT_NAME)?;
        }
        self.systemd
            .action(Scope::User, action, UNIT_NAME)
            .map_err(|e| ServiceError::StartFailed {
                message: e.0,
                status: self.status().unwrap_or(Status::NotInstalled),
                journal: self.journal(FAILURE_JOURNAL_LINES).unwrap_or_default(),
            })
    }

    /// Writes the unit if needed, then starts it. Nothing is started when the session lacks the uinput group.
    ///
    /// # Errors
    /// [`ServiceError::LogOutAndBackIn`], or a write or start failure.
    pub fn start(&self, spec: &UnitSpec, uinput: &UinputAccess) -> Result<(), ServiceError> {
        if let UinputAccess::NeedsRelogin { group } = uinput {
            return Err(ServiceError::LogOutAndBackIn {
                group: group.clone(),
            });
        }
        self.install(spec)?;
        self.start_job(Action::Start)
    }

    /// Writes the unit if needed, then restarts it (which starts a stopped one).
    ///
    /// # Errors
    /// As [`Service::start`].
    pub fn restart(&self, spec: &UnitSpec, uinput: &UinputAccess) -> Result<(), ServiceError> {
        if let UinputAccess::NeedsRelogin { group } = uinput {
            return Err(ServiceError::LogOutAndBackIn {
                group: group.clone(),
            });
        }
        self.install(spec)?;
        self.start_job(Action::Restart)
    }

    /// Brings the unit file in line with the settings. When the port or the binary changed and kanata is running
    /// (or starting), it is restarted so the change takes effect; a stopped unit is only rewritten.
    /// Returns whether the file changed.
    ///
    /// # Errors
    /// A write or restart failure.
    pub fn apply(&self, spec: &UnitSpec, uinput: &UinputAccess) -> Result<bool, ServiceError> {
        let changed = self.install(spec)?;
        if changed && matches!(self.status()?, Status::Running | Status::Starting) {
            self.restart(spec, uinput)?;
        }
        Ok(changed)
    }

    /// Stops the unit. A unit that is not installed is already stopped.
    ///
    /// # Errors
    /// The systemd failure.
    pub fn stop(&self) -> Result<(), ServiceError> {
        if self.status()? == Status::NotInstalled {
            return Ok(());
        }
        Ok(self.systemd.action(Scope::User, Action::Stop, UNIT_NAME)?)
    }

    /// Starts the unit at every login, writing it first if needed.
    ///
    /// # Errors
    /// A write or systemd failure.
    pub fn enable(&self, spec: &UnitSpec) -> Result<(), ServiceError> {
        self.install(spec)?;
        Ok(self
            .systemd
            .action(Scope::User, Action::Enable, UNIT_NAME)?)
    }

    /// Stops starting the unit at login. A unit that is not installed is already disabled.
    ///
    /// # Errors
    /// The systemd failure.
    pub fn disable(&self) -> Result<(), ServiceError> {
        if self.status()? == Status::NotInstalled {
            return Ok(());
        }
        Ok(self
            .systemd
            .action(Scope::User, Action::Disable, UNIT_NAME)?)
    }

    /// The directory of the unit file.
    #[must_use]
    pub fn unit_dir(&self) -> &Path {
        &self.unit_dir
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeSystemd;
    use super::*;

    fn spec(port: u16) -> UnitSpec {
        UnitSpec {
            binary: "/usr/local/bin/kanata".into(),
            config: "/state/kanata-gui/active.kbd".into(),
            port,
        }
    }

    struct Rig {
        dir: PathBuf,
        fake: FakeSystemd,
    }

    impl Rig {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("kanata-gui-svc-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self {
                fake: FakeSystemd::with_unit_dir(&dir),
                dir,
            }
        }
        fn service(&self) -> Service<&FakeSystemd> {
            Service::new(&self.fake, self.dir.clone())
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    const OK: UinputAccess = UinputAccess::Ready;

    #[test]
    fn status_mapping() {
        let p = |load: &str, active: &str, sub: &str, result: &str| UnitProperties {
            load_state: load.into(),
            active_state: active.into(),
            sub_state: sub.into(),
            result: result.into(),
            main_pid: 0,
            unit_file_state: String::new(),
            exec_start: String::new(),
        };
        let s = |p| Status::from_properties(&p);
        assert_eq!(
            s(p("not-found", "inactive", "dead", "success")),
            Status::NotInstalled
        );
        assert_eq!(
            s(p("loaded", "active", "running", "success")),
            Status::Running
        );
        assert_eq!(
            s(p("loaded", "activating", "start", "success")),
            Status::Starting
        );
        assert_eq!(
            s(p("loaded", "activating", "auto-restart", "exit-code")),
            Status::Starting
        );
        assert_eq!(
            s(p("loaded", "inactive", "dead", "success")),
            Status::Stopped
        );
        assert_eq!(
            s(p("loaded", "deactivating", "stop-sigterm", "success")),
            Status::Stopped
        );
        assert_eq!(
            s(p("loaded", "failed", "failed", "exit-code")),
            Status::Failed {
                reason: "kanata exited with an error".into(),
                start_limit_hit: false
            }
        );
        assert!(matches!(
            s(p("loaded", "failed", "failed", "start-limit-hit")),
            Status::Failed {
                start_limit_hit: true,
                ..
            }
        ));
    }

    #[test]
    fn show_output_parses() {
        let p = UnitProperties::parse(
            "LoadState=loaded\nActiveState=active\nSubState=running\nResult=success\nMainPID=4242\nUnitFileState=enabled\nExecStart={ path=/usr/bin/kanata ; argv[]=/usr/bin/kanata -c x }\n",
        );
        assert_eq!(p.main_pid, 4242);
        assert_eq!(p.unit_file_state, "enabled");
        assert!(p.exec_start.contains("path=/usr/bin/kanata"));
    }

    #[test]
    fn install_writes_then_reloads_and_skips_an_unchanged_file() {
        let rig = Rig::new("install");
        let svc = rig.service();
        assert_eq!(svc.status().unwrap(), Status::NotInstalled);
        assert!(svc.install(&spec(21000)).unwrap());
        assert_eq!(rig.fake.calls(), ["user daemon-reload"]);
        assert!(
            fs::read_to_string(svc.unit_path())
                .unwrap()
                .contains("--port 127.0.0.1:21000 --no-wait")
        );
        assert_eq!(svc.status().unwrap(), Status::Stopped);
        assert!(!svc.install(&spec(21000)).unwrap());
        assert_eq!(rig.fake.calls().len(), 1);
    }

    #[test]
    fn lifecycle_start_stop_restart_enable_disable() {
        let rig = Rig::new("lifecycle");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
        assert!(svc.main_pid().unwrap() > 0);
        let pid = svc.main_pid().unwrap();
        svc.restart(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
        assert_ne!(svc.main_pid().unwrap(), pid);
        svc.stop().unwrap();
        assert_eq!(svc.status().unwrap(), Status::Stopped);
        assert_eq!(svc.main_pid().unwrap(), 0);
        assert!(!svc.is_enabled().unwrap());
        svc.enable(&spec(21000)).unwrap();
        assert!(svc.is_enabled().unwrap());
        svc.disable().unwrap();
        assert!(!svc.is_enabled().unwrap());
        // restart starts a stopped unit
        svc.restart(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
    }

    #[test]
    fn stop_and_disable_of_a_missing_unit_are_no_ops() {
        let rig = Rig::new("missing");
        let svc = rig.service();
        svc.stop().unwrap();
        svc.disable().unwrap();
        assert_eq!(rig.fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn a_port_change_rewrites_reloads_and_restarts_a_running_unit() {
        let rig = Rig::new("port");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        rig.fake.clear_calls();
        assert!(svc.apply(&spec(22000), &OK).unwrap());
        assert_eq!(
            rig.fake.calls(),
            [
                "user daemon-reload",
                "user restart kanata-gui-kanata.service"
            ]
        );
        assert!(
            fs::read_to_string(svc.unit_path())
                .unwrap()
                .contains("127.0.0.1:22000")
        );
        rig.fake.clear_calls();
        assert!(!svc.apply(&spec(22000), &OK).unwrap());
        assert_eq!(rig.fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn a_binary_change_on_a_stopped_unit_only_rewrites() {
        let rig = Rig::new("binary");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        svc.stop().unwrap();
        rig.fake.clear_calls();
        let mut other = spec(21000);
        other.binary = "/opt/kanata/kanata".into();
        assert!(svc.apply(&other, &OK).unwrap());
        assert_eq!(rig.fake.calls(), ["user daemon-reload"]);
        assert_eq!(svc.status().unwrap(), Status::Stopped);
    }

    #[test]
    fn a_crashing_config_ends_in_failed_with_the_start_limit() {
        let rig = Rig::new("crash");
        let svc = rig.service();
        rig.fake.set_crashing(true);
        rig.fake.set_journal(&["kanata[1]: error in config"]);
        let err = svc.start(&spec(21000), &OK).unwrap_err();
        let ServiceError::StartFailed {
            status, journal, ..
        } = err
        else {
            panic!("{err}")
        };
        assert!(matches!(
            status,
            Status::Failed {
                start_limit_hit: true,
                ..
            }
        ));
        assert_eq!(journal, ["kanata[1]: error in config"]);
        assert!(matches!(
            svc.status().unwrap(),
            Status::Failed {
                start_limit_hit: true,
                ..
            }
        ));

        // fixing the config and starting again clears the failed state first
        rig.fake.set_crashing(false);
        svc.start(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
        assert!(
            rig.fake
                .calls()
                .contains(&"user reset-failed kanata-gui-kanata.service".to_owned())
        );
    }

    #[test]
    fn the_emergency_exit_leaves_the_unit_stopped_not_failed() {
        let rig = Rig::new("emergency");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        rig.fake.emergency_exit(UNIT_NAME);
        assert_eq!(svc.status().unwrap(), Status::Stopped);
        // a later start works without a reset
        rig.fake.clear_calls();
        svc.start(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
        assert!(!rig.fake.calls().iter().any(|c| c.contains("reset-failed")));
    }

    #[test]
    fn a_session_without_the_uinput_group_is_told_to_log_in_again() {
        let rig = Rig::new("uinput");
        let svc = rig.service();
        let err = svc
            .start(
                &spec(21000),
                &UinputAccess::NeedsRelogin {
                    group: "uinput".into(),
                },
            )
            .unwrap_err();
        assert!(matches!(&err, ServiceError::LogOutAndBackIn { group } if group == "uinput"));
        assert!(err.to_string().contains("log out and back in"));
        assert_eq!(rig.fake.calls(), Vec::<String>::new());
        assert!(!svc.unit_path().exists());
    }
}
