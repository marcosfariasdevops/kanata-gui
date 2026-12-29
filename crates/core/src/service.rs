//! The kanata systemd user unit: writing it, starting and stopping it, and reading its state.
//!
//! systemd is driven over D-Bus behind the [`Systemd`] trait ([ADR 0013](../../../docs/adr/0013-desktop-integrations.md)),
//! the same in a Flatpak ([ADR 0006](../../../docs/adr/0006-flatpak-sandbox.md)); only the journal is `journalctl`. Tests use a fake. Paths, the port and the uinput facts come in as values; nothing here reads the environment.
//! Decisions beyond ADR 0003 are in [ADR 0007](../../../docs/adr/0007-user-unit-and-foreign-kanata.md).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::instance::InstanceId;
use crate::sandbox::Sandbox;
use crate::text::{self, Message};

pub mod dbus;
pub mod journalctl;
pub mod migrate;
pub mod timer;
pub mod uinput;
pub mod unit;

#[cfg(any(test, feature = "fake"))]
// why: a test double behind the `fake` feature: a broken fake or a misused one is a failed test, so it panics where the
// real implementation returns an error
#[expect(clippy::expect_used, reason = "a test double panics on misuse")]
pub mod fake;

pub use timer::{REVERT_SERVICE, REVERT_TIMER, TransientTimer};
pub use uinput::{UinputAccess, uinput_access};
pub use unit::{
    LEGACY_UNIT_NAME, TEMPLATE_NAME, UNIT_NAME, UNIT_PREFIX, UnitSpec, default_port, dropin_text,
    is_ours, template_text, unit_name,
};

/// Whose systemd instance a call goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The user manager, on the session bus.
    User,
    /// The system instance; the app only reads it.
    System,
}

/// A verb on one unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    ResetFailed,
}

/// A failed systemd or `journalctl` call: systemd's or the program's own message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemdError(pub String);

impl fmt::Display for SystemdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SystemdError {}

/// What systemd says about a unit, as the raw strings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnitProperties {
    /// `Id`: the unit's name.
    pub id: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub result: String,
    pub main_pid: u32,
    pub unit_file_state: String,
    /// `NeedDaemonReload`: the file on disk is newer than the loaded unit.
    pub need_daemon_reload: bool,
    /// The raw `ExecStart` value, `{ path=... ; argv[]=... ; ... }`. It is the loaded definition: after a
    /// `daemon-reload` it is the new one even while the old process still runs.
    pub exec_start: String,
}

impl UnitProperties {
    /// Whether the unit starts at login. `enabled` and `enabled-runtime` (enabled until reboot) do. `linked` does
    /// not: a link makes the file visible, it does not add the unit to any target.
    #[must_use]
    pub fn enabled(&self) -> bool {
        is_enabled_state(&self.unit_file_state)
    }
}

/// Whether a `UnitFileState` value means the unit starts at login: `enabled` or `enabled-runtime`.
#[must_use]
pub fn is_enabled_state(state: &str) -> bool {
    matches!(state, "enabled" | "enabled-runtime")
}

/// One service unit in a listing, enough to decide whether to look closer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedUnit {
    pub name: String,
    /// `active`, `activating` or `reloading`.
    pub active: bool,
    /// Starts at login ([`is_enabled_state`]).
    pub enabled: bool,
}

/// What a watch on a unit says after a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The unit's properties changed since the last wait; what changed is read again with [`Systemd::properties`].
    Changed,
    /// Nothing happened within the time.
    Quiet,
    /// The watch is over (the bus went away): make a new one.
    Ended,
}

/// The changes of one unit, as systemd announces them.
pub trait UnitChanges: Send {
    /// Waits up to `timeout` for a change. Changes that arrived meanwhile count as one.
    fn wait(&self, timeout: std::time::Duration) -> Change;
}

/// systemd as the app uses it. [`dbus::DbusSystemd`] is the real one.
pub trait Systemd {
    /// Starts following a unit's properties, or `None` when this systemd cannot announce them (the caller reads on a
    /// clock). A change between the unit being loaded and the watch starting is missed, so the caller reads
    /// [`Systemd::properties`] once after this returns.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    fn watch_unit(
        &self,
        _scope: Scope,
        _unit: &str,
    ) -> Result<Option<Box<dyn UnitChanges>>, SystemdError> {
        Ok(None)
    }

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
    /// The properties of several units with one call, in any order (match by `id`).
    ///
    /// # Errors
    /// When systemd cannot be reached.
    fn properties_many(
        &self,
        scope: Scope,
        units: &[String],
    ) -> Result<Vec<UnitProperties>, SystemdError>;
    /// The service units that are loaded or installed, with whether each is active and enabled.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    fn list_services(&self, scope: Scope) -> Result<Vec<ListedUnit>, SystemdError>;
    /// The last `lines` journal lines of a user unit.
    ///
    /// # Errors
    /// The program's message.
    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError>;
    /// Makes a transient timer and its service in the user manager with one `StartTransientUnit`, and waits for the
    /// timer's start job.
    ///
    /// # Errors
    /// systemd's message, for example when a unit of the same name is still loaded.
    fn start_transient_timer(&self, timer: &TransientTimer) -> Result<(), SystemdError>;
    /// When a user timer fires next, as its `NextElapseUSecMonotonic`: a time on `CLOCK_MONOTONIC`. `None` when the
    /// timer is not loaded or not waiting.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    fn next_elapse(&self, timer: &str) -> Result<Option<std::time::Duration>, SystemdError>;
}

impl<T: Systemd + ?Sized> Systemd for std::sync::Arc<T> {
    fn watch_unit(
        &self,
        scope: Scope,
        unit: &str,
    ) -> Result<Option<Box<dyn UnitChanges>>, SystemdError> {
        (**self).watch_unit(scope, unit)
    }
    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        (**self).daemon_reload(scope)
    }
    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        (**self).action(scope, action, unit)
    }
    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        (**self).properties(scope, unit)
    }
    fn properties_many(
        &self,
        scope: Scope,
        units: &[String],
    ) -> Result<Vec<UnitProperties>, SystemdError> {
        (**self).properties_many(scope, units)
    }
    fn list_services(&self, scope: Scope) -> Result<Vec<ListedUnit>, SystemdError> {
        (**self).list_services(scope)
    }
    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        (**self).journal(unit, lines)
    }
    fn start_transient_timer(&self, timer: &TransientTimer) -> Result<(), SystemdError> {
        (**self).start_transient_timer(timer)
    }
    fn next_elapse(&self, timer: &str) -> Result<Option<std::time::Duration>, SystemdError> {
        (**self).next_elapse(timer)
    }
}

impl<T: Systemd + ?Sized> Systemd for &T {
    fn watch_unit(
        &self,
        scope: Scope,
        unit: &str,
    ) -> Result<Option<Box<dyn UnitChanges>>, SystemdError> {
        (**self).watch_unit(scope, unit)
    }
    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        (**self).daemon_reload(scope)
    }
    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        (**self).action(scope, action, unit)
    }
    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        (**self).properties(scope, unit)
    }
    fn properties_many(
        &self,
        scope: Scope,
        units: &[String],
    ) -> Result<Vec<UnitProperties>, SystemdError> {
        (**self).properties_many(scope, units)
    }
    fn list_services(&self, scope: Scope) -> Result<Vec<ListedUnit>, SystemdError> {
        (**self).list_services(scope)
    }
    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        (**self).journal(unit, lines)
    }
    fn start_transient_timer(&self, timer: &TransientTimer) -> Result<(), SystemdError> {
        (**self).start_transient_timer(timer)
    }
    fn next_elapse(&self, timer: &str) -> Result<Option<std::time::Duration>, SystemdError> {
        (**self).next_elapse(timer)
    }
}

/// What the UI shows about our unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// There is no unit file loaded.
    NotInstalled,
    /// The unit file is loaded but systemd cannot use it (`bad-setting`, `error`) or it is masked.
    Broken {
        load_state: String,
    },
    /// Starting, or waiting to be restarted after a failure (`activating`, including `auto-restart`).
    Starting,
    Running,
    /// `deactivating`: kanata is being stopped.
    Stopping,
    /// Inactive: never started, stopped by the user, or ended by the emergency exit (LCtrl+Space+Esc raises
    /// SIGTERM, which systemd counts as a clean stop, ADR 0003). Not a failure.
    Stopped,
    /// The unit is in the `failed` state.
    Failed {
        /// Why, from systemd's `Result`.
        reason: FailReason,
        /// systemd stopped retrying: the start limit was hit.
        start_limit_hit: bool,
    },
}

impl Status {
    /// Maps `LoadState`, `ActiveState` and `Result` into the enum.
    #[must_use]
    pub fn from_properties(p: &UnitProperties) -> Self {
        match p.load_state.as_str() {
            "not-found" => return Self::NotInstalled,
            "bad-setting" | "error" | "masked" => {
                return Self::Broken {
                    load_state: p.load_state.clone(),
                };
            }
            _ => {}
        }
        match p.active_state.as_str() {
            "active" | "reloading" => Self::Running,
            "activating" => Self::Starting,
            "deactivating" => Self::Stopping,
            "failed" => Self::Failed {
                reason: failure_reason(&p.result),
                start_limit_hit: p.result == "start-limit-hit",
            },
            _ => Self::Stopped,
        }
    }
}

/// Why a unit failed, from systemd's `Result`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    /// `start-limit-hit`: systemd stopped restarting it.
    StartLimit,
    /// `exit-code`.
    Exit,
    /// `signal` or `core-dump`.
    Signal,
    /// `timeout`.
    Timeout,
    /// `resources`.
    Resources,
    /// Any other result.
    Other,
}

impl FailReason {
    /// What the user reads.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::StartLimit => Message::FailStartLimit,
            Self::Exit => Message::FailExit,
            Self::Signal => Message::FailSignal,
            Self::Timeout => Message::FailTimeout,
            Self::Resources => Message::FailResources,
            Self::Other => Message::FailOther,
        }
    }
}

fn failure_reason(result: &str) -> FailReason {
    match result {
        "start-limit-hit" => FailReason::StartLimit,
        "exit-code" => FailReason::Exit,
        "signal" | "core-dump" => FailReason::Signal,
        "timeout" => FailReason::Timeout,
        "resources" => FailReason::Resources,
        _ => FailReason::Other,
    }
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
    /// The start job failed. `status` is the unit's state right after the failure, which is usually not final: with
    /// `Restart=on-failure` the unit sits in `Starting` (`auto-restart`) and reaches `Failed` with the start
    /// limit only after more tries, so the caller polls [`Service::status`] afterwards. `journal` says why.
    StartFailed {
        message: String,
        status: Status,
        journal: Vec<String>,
    },
}

impl ServiceError {
    /// What the user reads.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Io(e) => Message::UnitFileNotWritten {
                detail: e.to_string(),
            },
            Self::Systemd(e) => Message::SystemdFailed {
                detail: e.0.clone(),
            },
            Self::LogOutAndBackIn { group } => Message::LogOutAndBackIn {
                group: group.clone(),
            },
            Self::StartFailed { message, .. } => Message::StartFailed {
                message: message.clone(),
            },
        }
    }
}

// why: for a log; what the user reads is `ServiceError::message`
impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&text::english(&self.message()))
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

/// One instance of our unit: the template and the instance's drop-in in `unit_dir`, and the systemd calls on the instance
/// ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)).
pub struct Service<S> {
    systemd: S,
    unit_dir: PathBuf,
    sandbox: Sandbox,
    instance: InstanceId,
}

impl<S: Systemd> Service<S> {
    /// The default instance. `unit_dir` is `<config dir>/systemd/user`, resolved by the caller.
    pub fn new(systemd: S, unit_dir: PathBuf) -> Self {
        Self {
            systemd,
            unit_dir,
            sandbox: Sandbox::None,
            instance: InstanceId::Default,
        }
    }

    /// The same service in a sandbox: the unit's `ExecStart` names the host's path to a file the app sees under
    /// `/app` ([`Sandbox::host_path`]).
    #[must_use]
    pub fn in_sandbox(mut self, sandbox: Sandbox) -> Self {
        self.sandbox = sandbox;
        self
    }

    /// The same service on another instance.
    #[must_use]
    pub fn for_instance(mut self, instance: InstanceId) -> Self {
        self.instance = instance;
        self
    }

    /// The instance it acts on.
    #[must_use]
    pub const fn instance(&self) -> InstanceId {
        self.instance
    }

    /// The instance's unit name.
    #[must_use]
    pub fn unit(&self) -> String {
        unit_name(self.instance)
    }

    /// Where the template lives.
    #[must_use]
    pub fn unit_path(&self) -> PathBuf {
        self.unit_dir.join(TEMPLATE_NAME)
    }

    /// Where the instance's port drop-in lives.
    #[must_use]
    pub fn dropin_path(&self) -> PathBuf {
        self.unit_dir
            .join(unit::dropin_dir_name(self.instance))
            .join(unit::PORT_DROPIN)
    }

    /// Makes systemd's loaded instance match `spec`: writes the template and the instance's drop-in when their text
    /// differs (atomically), then runs `daemon-reload` when systemd says it needs one (`NeedDaemonReload`, or the unit is
    /// not loaded yet). The reload decision comes from systemd, not from whether this call wrote, so a reload that failed
    /// after a write is retried by the next call. Returns whether a reload ran, that is, whether the loaded unit changed.
    ///
    /// # Errors
    /// An invalid path, a write error or a failed reload.
    pub fn install(&self, spec: &UnitSpec) -> Result<bool, ServiceError> {
        let template = template_text(&UnitSpec {
            binary: self.sandbox.host_path(&spec.binary),
            ..spec.clone()
        })?;
        if !fs::read_to_string(self.unit_path()).is_ok_and(|old| old == template) {
            unit::write_atomic(&self.unit_dir, TEMPLATE_NAME, &template)?;
        }
        let dropin = dropin_text(spec.port);
        if !fs::read_to_string(self.dropin_path()).is_ok_and(|old| old == dropin) {
            unit::write_atomic(
                &self.unit_dir.join(unit::dropin_dir_name(self.instance)),
                unit::PORT_DROPIN,
                &dropin,
            )?;
        }
        let p = self.systemd.properties(Scope::User, &self.unit())?;
        if p.need_daemon_reload || p.load_state == "not-found" {
            self.systemd.daemon_reload(Scope::User)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// The unit's state.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn status(&self) -> Result<Status, ServiceError> {
        Ok(Status::from_properties(
            &self.systemd.properties(Scope::User, &self.unit())?,
        ))
    }

    /// The status and the pid of kanata (0 when none runs) from one read of the unit.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn status_with_pid(&self) -> Result<(Status, u32), ServiceError> {
        let properties = self.systemd.properties(Scope::User, &self.unit())?;
        Ok((Status::from_properties(&properties), properties.main_pid))
    }

    /// The pid of kanata, 0 when none runs.
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn main_pid(&self) -> Result<u32, ServiceError> {
        Ok(self.systemd.properties(Scope::User, &self.unit())?.main_pid)
    }

    /// Whether the unit starts at login (`enabled` or `enabled-runtime`).
    ///
    /// # Errors
    /// When systemd cannot be reached.
    pub fn is_enabled(&self) -> Result<bool, ServiceError> {
        Ok(self
            .systemd
            .properties(Scope::User, &self.unit())?
            .enabled())
    }

    /// The last `lines` journal lines.
    ///
    /// # Errors
    /// The journal program's message.
    pub fn journal(&self, lines: usize) -> Result<Vec<String>, ServiceError> {
        Ok(self.systemd.journal(&self.unit(), lines)?)
    }

    /// The last `lines` journal lines, or, where they cannot be read, the reason as the one line (in a Flatpak it names the
    /// host command): what a failure carries, so that it never shows an empty journal without saying why.
    #[must_use]
    pub fn journal_or_reason(&self, lines: usize) -> Vec<String> {
        self.journal(lines).unwrap_or_else(|e| vec![e.to_string()])
    }

    fn start_job(&self, action: Action) -> Result<(), ServiceError> {
        let unit = self.unit();
        if matches!(self.status()?, Status::Failed { .. }) {
            // after the start limit systemd refuses to start the unit until the failed state is cleared
            self.systemd
                .action(Scope::User, Action::ResetFailed, &unit)?;
        }
        self.systemd
            .action(Scope::User, action, &unit)
            .map_err(|e| ServiceError::StartFailed {
                message: e.0,
                status: self.status().unwrap_or(Status::NotInstalled),
                journal: self.journal_or_reason(FAILURE_JOURNAL_LINES),
            })
    }

    /// Installs, then runs `action`; when the loaded unit just changed under a running or starting kanata the
    /// action is a restart, because a plain start would leave the old process (and its old port) in place.
    fn bring_up(
        &self,
        spec: &UnitSpec,
        uinput: &UinputAccess,
        action: Action,
    ) -> Result<bool, ServiceError> {
        if let UinputAccess::NeedsRelogin { group } = uinput {
            return Err(ServiceError::LogOutAndBackIn {
                group: group.clone(),
            });
        }
        let reloaded = self.install(spec)?;
        let action = if reloaded && matches!(self.status()?, Status::Running | Status::Starting) {
            Action::Restart
        } else {
            action
        };
        self.start_job(action)?;
        Ok(reloaded)
    }

    /// Writes the unit if needed, then starts it. Nothing is started when the session lacks the uinput group.
    /// On [`ServiceError::StartFailed`] poll [`Service::status`]: the unit may still be retrying.
    ///
    /// # Errors
    /// [`ServiceError::LogOutAndBackIn`], or a write or start failure.
    pub fn start(&self, spec: &UnitSpec, uinput: &UinputAccess) -> Result<(), ServiceError> {
        self.bring_up(spec, uinput, Action::Start).map(drop)
    }

    /// Writes the unit if needed, then restarts it (which starts a stopped one).
    ///
    /// # Errors
    /// As [`Service::start`].
    pub fn restart(&self, spec: &UnitSpec, uinput: &UinputAccess) -> Result<(), ServiceError> {
        self.bring_up(spec, uinput, Action::Restart).map(drop)
    }

    /// Brings systemd's unit in line with the settings. When the loaded unit changed (a new port or binary) and
    /// kanata is running or starting, it is restarted so the change takes effect; a stopped unit is only
    /// reloaded. A reload that failed leaves systemd's `NeedDaemonReload` set, so calling this again retries the
    /// reload and the restart. Returns whether the loaded unit changed.
    ///
    /// # Errors
    /// A write, reload or restart failure.
    pub fn apply(&self, spec: &UnitSpec, uinput: &UinputAccess) -> Result<bool, ServiceError> {
        let reloaded = self.install(spec)?;
        if reloaded && matches!(self.status()?, Status::Running | Status::Starting) {
            self.restart(spec, uinput)?;
        }
        Ok(reloaded)
    }

    /// Stops the unit. A unit that is not installed is already stopped.
    ///
    /// # Errors
    /// The systemd failure.
    pub fn stop(&self) -> Result<(), ServiceError> {
        if self.status()? == Status::NotInstalled {
            return Ok(());
        }
        Ok(self
            .systemd
            .action(Scope::User, Action::Stop, &self.unit())?)
    }

    /// Starts the unit at every login, writing it first if needed.
    ///
    /// # Errors
    /// A write or systemd failure.
    pub fn enable(&self, spec: &UnitSpec) -> Result<(), ServiceError> {
        self.install(spec)?;
        Ok(self
            .systemd
            .action(Scope::User, Action::Enable, &self.unit())?)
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
            .action(Scope::User, Action::Disable, &self.unit())?)
    }

    /// Takes the instance out: stops and disables it, deletes its drop-in and its directory, and reloads systemd. What is
    /// already gone is no failure.
    ///
    /// # Errors
    /// The systemd failure, or a file that cannot be deleted.
    pub fn remove_instance(&self) -> Result<(), ServiceError> {
        self.stop()?;
        self.disable()?;
        remove_if_there(&self.dropin_path())?;
        let dir = self.unit_dir.join(unit::dropin_dir_name(self.instance));
        match fs::remove_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.systemd.daemon_reload(Scope::User)?;
        Ok(())
    }

    /// Takes our unit out of the account: [`Service::remove_instance`] for this instance, then the template is deleted and
    /// systemd reloaded, so that nothing of ours is loaded any more. Call it on the default instance after removing the
    /// keyboards' instances. Nothing to take out is a no-op.
    ///
    /// # Errors
    /// The systemd failure, or a file that cannot be deleted.
    pub fn uninstall(&self) -> Result<(), ServiceError> {
        self.remove_instance()?;
        remove_if_there(&self.unit_path())?;
        self.systemd.daemon_reload(Scope::User)?;
        Ok(())
    }

    /// The directory of the unit file.
    #[must_use]
    pub fn unit_dir(&self) -> &Path {
        &self.unit_dir
    }
}

/// Deletes `path`; one that is not there is already gone.
fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeSystemd;
    use super::*;

    fn spec(port: u16) -> UnitSpec {
        UnitSpec {
            binary: "/usr/local/bin/kanata".into(),
            state_dir: "/state/kanata-gui".into(),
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
    const RESTART: &str = "user restart kanata-gui-kanata@default.service";

    #[test]
    fn status_mapping() {
        let p = |load: &str, active: &str, result: &str| UnitProperties {
            load_state: load.into(),
            active_state: active.into(),
            result: result.into(),
            ..UnitProperties::default()
        };
        let s = |p| Status::from_properties(&p);
        assert_eq!(
            s(p("not-found", "inactive", "success")),
            Status::NotInstalled
        );
        assert_eq!(s(p("loaded", "active", "success")), Status::Running);
        assert_eq!(s(p("loaded", "activating", "success")), Status::Starting);
        assert_eq!(s(p("loaded", "activating", "exit-code")), Status::Starting);
        assert_eq!(s(p("loaded", "inactive", "success")), Status::Stopped);
        assert_eq!(s(p("loaded", "deactivating", "success")), Status::Stopping);
        for bad in ["bad-setting", "error", "masked"] {
            assert_eq!(
                s(p(bad, "inactive", "success")),
                Status::Broken {
                    load_state: bad.into()
                }
            );
        }
        assert_eq!(
            s(p("loaded", "failed", "exit-code")),
            Status::Failed {
                reason: FailReason::Exit,
                start_limit_hit: false
            }
        );
        assert!(matches!(
            s(p("loaded", "failed", "start-limit-hit")),
            Status::Failed {
                start_limit_hit: true,
                ..
            }
        ));
    }

    #[test]
    fn enabled_states() {
        for (state, want) in [
            ("enabled", true),
            ("enabled-runtime", true),
            ("linked", false),
            ("linked-runtime", false),
            ("disabled", false),
            ("static", false),
            ("masked", false),
        ] {
            assert_eq!(is_enabled_state(state), want, "{state}");
        }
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
                .contains("--port 127.0.0.1:${KANATA_GUI_PORT} --no-wait")
        );
        assert_eq!(
            fs::read_to_string(svc.dropin_path()).unwrap(),
            dropin_text(21000)
        );
        assert_eq!(svc.status().unwrap(), Status::Stopped);
        assert!(!svc.install(&spec(21000)).unwrap());
        assert_eq!(rig.fake.calls().len(), 1);
    }

    #[test]
    fn a_reload_that_ran_outside_the_app_is_not_repeated() {
        let rig = Rig::new("external");
        let svc = rig.service();
        svc.install(&spec(21000)).unwrap();
        // the file changes on disk (say, by an earlier run that wrote it and crashed before reloading) ...
        fs::write(svc.dropin_path(), dropin_text(22000)).unwrap();
        // ... and the user's own `systemctl --user daemon-reload` picks it up
        rig.fake.daemon_reload(Scope::User).unwrap();
        rig.fake.clear_calls();
        assert!(!svc.install(&spec(22000)).unwrap());
        assert_eq!(rig.fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn lifecycle_start_stop_restart_enable_disable() {
        let rig = Rig::new("lifecycle");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
        let pid = svc.main_pid().unwrap();
        assert!(pid > 0);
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
        svc.restart(&spec(21000), &OK).unwrap();
        assert_eq!(svc.status().unwrap(), Status::Running);
    }

    #[test]
    fn uninstall_stops_disables_deletes_the_file_and_reloads() {
        let rig = Rig::new("uninstall");
        let svc = rig.service();
        svc.enable(&spec(21000)).unwrap();
        svc.start(&spec(21000), &OK).unwrap();
        assert!(svc.unit_path().exists());
        rig.fake.clear_calls();
        svc.uninstall().unwrap();
        assert_eq!(svc.status().unwrap(), Status::NotInstalled);
        assert!(!svc.unit_path().exists());
        assert!(!svc.dropin_path().exists());
        let calls = rig.fake.calls();
        let at = |what: &str| calls.iter().position(|c| c.ends_with(what)).unwrap();
        assert!(
            at("stop kanata-gui-kanata@default.service")
                < at("disable kanata-gui-kanata@default.service")
        );
        assert!(at("disable kanata-gui-kanata@default.service") < at("daemon-reload"));
        // nothing left to take out: still a success
        svc.uninstall().unwrap();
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
        assert_eq!(rig.fake.calls(), ["user daemon-reload", RESTART]);
        assert!(
            fs::read_to_string(svc.dropin_path())
                .unwrap()
                .contains("KANATA_GUI_PORT=22000")
        );
        rig.fake.clear_calls();
        assert!(!svc.apply(&spec(22000), &OK).unwrap());
        assert_eq!(rig.fake.calls(), Vec::<String>::new());
    }

    #[test]
    fn a_failed_reload_is_retried_with_its_restart_by_the_next_apply() {
        let rig = Rig::new("reload-fails");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        let pid = svc.main_pid().unwrap();
        rig.fake.clear_calls();
        rig.fake.fail_next_reload();
        assert!(svc.apply(&spec(22000), &OK).is_err());
        assert_eq!(
            rig.fake.calls(),
            ["user daemon-reload"],
            "no restart after a failed reload"
        );
        assert_eq!(svc.main_pid().unwrap(), pid, "the old kanata still runs");
        // the file on disk already has the new text: the retry must not depend on writing it again
        assert!(svc.apply(&spec(22000), &OK).unwrap());
        assert_eq!(
            rig.fake.calls(),
            ["user daemon-reload", "user daemon-reload", RESTART]
        );
        assert_ne!(svc.main_pid().unwrap(), pid);
    }

    #[test]
    fn start_on_a_running_unit_whose_reload_was_pending_restarts_it() {
        let rig = Rig::new("start-pending");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        rig.fake.fail_next_reload();
        assert!(svc.start(&spec(22000), &OK).is_err());
        rig.fake.clear_calls();
        svc.start(&spec(22000), &OK).unwrap();
        assert_eq!(rig.fake.calls(), ["user daemon-reload", RESTART]);
    }

    #[test]
    fn a_binary_change_on_a_stopped_unit_only_reloads() {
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
    fn a_crashing_config_retries_and_ends_in_failed_with_the_start_limit() {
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
        // the start job failed, but the unit is waiting to be restarted: not final yet
        assert_eq!(status, Status::Starting);
        assert_eq!(journal, ["kanata[1]: error in config"]);
        for _ in 0..3 {
            rig.fake.advance();
            assert_eq!(svc.status().unwrap(), Status::Starting);
        }
        rig.fake.advance();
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
                .contains(&"user reset-failed kanata-gui-kanata@default.service".to_owned())
        );
    }

    #[test]
    fn a_retry_that_succeeds_ends_running() {
        let rig = Rig::new("flaky");
        let svc = rig.service();
        rig.fake.set_crashing(true);
        assert!(svc.start(&spec(21000), &OK).is_err());
        rig.fake.set_crashing(false);
        rig.fake.advance();
        assert_eq!(svc.status().unwrap(), Status::Running);
    }

    #[test]
    fn the_emergency_exit_leaves_the_unit_stopped_not_failed() {
        let rig = Rig::new("emergency");
        let svc = rig.service();
        svc.start(&spec(21000), &OK).unwrap();
        rig.fake.emergency_exit(UNIT_NAME);
        assert_eq!(svc.status().unwrap(), Status::Stopped);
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

    #[test]
    fn two_instances_share_the_template_and_keep_their_own_port_and_state() {
        let rig = Rig::new("instances");
        let default = rig.service();
        let keyboard = rig.service().for_instance(InstanceId::Keyboard(1));
        default.start(&spec(21000), &OK).unwrap();
        keyboard.start(&spec(21001), &OK).unwrap();
        assert_eq!(default.status().unwrap(), Status::Running);
        assert_eq!(keyboard.status().unwrap(), Status::Running);
        assert_eq!(default.unit_path(), keyboard.unit_path());
        assert_ne!(default.dropin_path(), keyboard.dropin_path());
        assert!(
            fs::read_to_string(keyboard.dropin_path())
                .unwrap()
                .contains("KANATA_GUI_PORT=21001")
        );
        let pid = default.main_pid().unwrap();
        rig.fake.clear_calls();
        // a port change of one instance restarts that one only
        assert!(keyboard.apply(&spec(21002), &OK).unwrap());
        assert_eq!(
            rig.fake.calls(),
            [
                "user daemon-reload",
                "user restart kanata-gui-kanata@1.service"
            ]
        );
        assert_eq!(default.main_pid().unwrap(), pid);
        keyboard.remove_instance().unwrap();
        assert_eq!(default.status().unwrap(), Status::Running);
        assert!(!keyboard.dropin_path().exists());
        assert!(default.unit_path().exists());
    }
}
