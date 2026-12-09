//! The pending revert ([ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)): the record an apply leaves in the state
//! directory, the transient user timer that runs `kanata-gui-ctl revert` when nobody answers, Keep, and the revert itself.
//!
//! The revert does not depend on the app being alive: the user manager runs it from the timer, through the
//! `kanata-gui-ctl` binary, which is [`revert`] behind a command line. The record holds everything a revert needs, so
//! it reads nothing else, and no environment: the directory comes as an argument. One lock (`pending-revert.lock`, an
//! exclusive `flock`) serialises Keep and a revert.
//!
//! The apply that writes the record and starts the timer is the session's (#21); so is reverting a record whose timer
//! was lost ([`orphaned`]) when a session starts.

use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::fsutil;
use crate::kanata::tcp::{Command, Event, KanataLink, ReloadOutcome};
use crate::service::{
    Action, REVERT_SERVICE, REVERT_TIMER, Scope, Systemd, SystemdError, TransientTimer, UNIT_NAME,
};
use crate::settings::{Problem, Slot, State};

#[cfg(test)]
mod tests;

/// The record's file in the state directory, next to active.kbd.
pub const RECORD_FILE: &str = "pending-revert.toml";
/// The lock Keep and a revert take, in the same directory.
pub const LOCK_FILE: &str = "pending-revert.lock";
/// Where the packages install `kanata-gui-ctl` (`kanata-gui-common`, ADR 0015).
pub const CTL_PATH: &str = "/usr/libexec/kanata-gui/kanata-gui-ctl";

/// The record's format; a record of a newer one is not read.
const VERSION: i64 = 1;

/// What a restart-class countdown adds: kanata's two second start delay and its half-second release phase, rounded up,
/// because the timer is made before the restart and the remap goes live only after it (ADR 0012).
pub const RESTART_DELAY: Duration = Duration::from_secs(3);

/// How the apply brought the new config in, and so how the revert brings the old one back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// `Reload` over kanata's TCP port.
    Reload,
    /// A restart of the unit.
    Restart,
}

impl Class {
    /// The length of the timer for a countdown of `shown`: a restart-class change adds [`RESTART_DELAY`].
    #[must_use]
    pub fn timer_length(self, shown: Duration) -> Duration {
        match self {
            Self::Reload => shown,
            Self::Restart => shown + RESTART_DELAY,
        }
    }
}

/// The unit file as it was before an apply that changed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitBackup {
    /// The unit file's absolute path.
    pub path: PathBuf,
    /// Its text; `None` when there was no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_text: Option<String>,
}

/// Everything a revert needs (ADR 0012, "The record").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The absolute path of active.kbd.
    pub active: PathBuf,
    /// active.kbd's text before the apply; `None` when there was no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_text: Option<String>,
    /// The active preset before the apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_preset: Option<String>,
    /// Whether kanata's unit was active before the apply.
    pub was_active: bool,
    pub class: Class,
    /// The port kanata listened on before the apply.
    pub port: u16,
    /// The unit file before the apply, when the apply changed it (the port, the binary).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<UnitBackup>,
}

/// Why a step of the revert, Keep or the timer failed.
#[derive(Debug)]
pub enum Error {
    /// A file could not be read, written or removed.
    Io { path: PathBuf, error: io::Error },
    /// The record is not one this build reads.
    Record { path: PathBuf, reason: String },
    /// `state.toml` could not take the previous preset.
    State(Problem),
    /// A systemd call failed.
    Systemd(SystemdError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Self::Record { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::State(problem) => write!(f, "{problem}"),
            Self::Systemd(e) => write!(f, "systemd: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<SystemdError> for Error {
    fn from(e: SystemdError) -> Self {
        Self::Systemd(e)
    }
}

fn io_at(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |error| Error::Io {
        path: path.to_path_buf(),
        error,
    }
}

/// The record in `state_dir`, or `None` when none is pending (or the directory does not exist).
///
/// # Errors
/// [`Error::Io`] when it cannot be read, [`Error::Record`] when it is not TOML, has no valid `version`, is of a newer
/// version or misses a key.
pub fn read(state_dir: &Path) -> Result<Option<Record>, Error> {
    let path = state_dir.join(RECORD_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_at(&path)(e)),
    };
    let bad = |reason: String| Error::Record {
        path: path.clone(),
        reason,
    };
    let mut table: toml::Table = toml::from_str(&text).map_err(|e| bad(e.to_string()))?;
    match table.remove("version").and_then(|v| v.as_integer()) {
        Some(VERSION) => {}
        Some(found) if found > VERSION => {
            return Err(bad(format!(
                "version {found} is newer than this build's {VERSION}"
            )));
        }
        _ => return Err(bad("no valid version".to_owned())),
    }
    table.try_into().map(Some).map_err(|e| bad(e.to_string()))
}

/// Writes the record atomically, with mode 0600 (it holds config text), creating `state_dir` with mode 0700.
///
/// # Errors
/// [`Error::Io`].
pub fn write(state_dir: &Path, record: &Record) -> Result<(), Error> {
    fsutil::ensure_private_dir(state_dir).map_err(io_at(state_dir))?;
    let path = state_dir.join(RECORD_FILE);
    let body = toml::to_string(record).map_err(|e| Error::Record {
        path: path.clone(),
        reason: e.to_string(),
    })?;
    fsutil::write_atomic(&path, format!("version = {VERSION}\n{body}").as_bytes())
        .map_err(io_at(&path))
}

fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_at(path)(e)),
        _ => Ok(()),
    }
}

/// Opens the lock file, creating it with mode 0600.
fn lock_file(state_dir: &Path) -> Result<File, Error> {
    let path = state_dir.join(LOCK_FILE);
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(io_at(&path))
}

/// Tries the lock without waiting for its holder, but rides out a release that is not visible yet: a flock lives as long
/// as any duplicate of the descriptor, and a process forked by another thread holds one between its fork and its exec
/// (the descriptor is close-on-exec). A real holder (a revert, an apply) keeps the lock far longer than this wait.
/// Returns whether the lock was taken.
fn try_lock_settled(lock: &File) -> io::Result<bool> {
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) if Instant::now() >= deadline => return Ok(false),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// Makes the revert timer: after `length` the user manager runs `<ctl> revert --state-dir <state_dir>`. `ctl` is the path
/// the host's manager runs, resolved by the caller at each apply (in a Flatpak, the host's path through `current/active`).
/// Write the record first: the timer reverts what it holds.
///
/// # Errors
/// [`Error::Io`] when a path is not absolute or not UTF-8, [`Error::Systemd`] when systemd refused the units.
pub fn schedule<S: Systemd>(
    systemd: &S,
    ctl: &Path,
    state_dir: &Path,
    length: Duration,
) -> Result<(), Error> {
    let timer = TransientTimer::revert(ctl, state_dir, length).map_err(io_at(ctl))?;
    Ok(systemd.start_transient_timer(&timer)?)
}

/// What Keep did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The timer is stopped and the record removed: the new config stays.
    Kept,
    /// There was no record.
    NothingPending,
    /// A revert holds the lock: it runs, and the change is being reverted.
    Reverting,
}

/// Keep: stops the timer and removes the record, under the lock, without waiting for it.
///
/// # Errors
/// A systemd or file error; the record stays and the timer may still fire.
pub fn keep<S: Systemd>(state_dir: &Path, systemd: &S) -> Result<Kept, Error> {
    if read(state_dir)?.is_none() {
        return Ok(Kept::NothingPending);
    }
    let lock = lock_file(state_dir)?;
    if !try_lock_settled(&lock).map_err(io_at(&state_dir.join(LOCK_FILE)))? {
        return Ok(Kept::Reverting);
    }
    if read(state_dir)?.is_none() {
        return Ok(Kept::NothingPending);
    }
    stop_timer(systemd)?;
    remove(&state_dir.join(RECORD_FILE))?;
    Ok(Kept::Kept)
}

/// The time on `CLOCK_MONOTONIC`, the clock of the timer's `NextElapseUSecMonotonic` (in a sandbox too).
#[must_use]
pub fn monotonic_now() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    // why: CLOCK_MONOTONIC counts from boot and is never negative
    Duration::new(
        u64::try_from(t.tv_sec).unwrap_or(0),
        u32::try_from(t.tv_nsec).unwrap_or(0),
    )
}

/// The countdown's time left, from the timer's next elapse and `now` ([`monotonic_now`]); `None` while no timer waits.
///
/// # Errors
/// When systemd cannot be reached.
pub fn remaining<S: Systemd>(systemd: &S, now: Duration) -> Result<Option<Duration>, Error> {
    Ok(systemd
        .next_elapse(REVERT_TIMER)?
        .map(|at| at.saturating_sub(now)))
}

/// The lock Keep and a revert take, held until the value is dropped. An apply holds it from writing the record until
/// the timer is made, so that no session takes the record for one whose timer was lost meanwhile ([`orphaned`]).
pub struct Lock {
    _file: File,
}

/// Takes the lock, waiting for a revert that holds it.
///
/// # Errors
/// [`Error::Io`] when the lock file cannot be made or locked.
pub fn lock(state_dir: &Path) -> Result<Lock, Error> {
    fsutil::ensure_private_dir(state_dir).map_err(io_at(state_dir))?;
    let file = lock_file(state_dir)?;
    file.lock().map_err(io_at(&state_dir.join(LOCK_FILE)))?;
    Ok(Lock { _file: file })
}

/// Whether a record waits with neither the timer waiting nor its service running: the timer was lost (a logout, a
/// reboot, a revert that failed), and the record is to be reverted at once (ADR 0012, "A record without a timer").
/// While someone holds the lock (an apply making its timer, a revert, Keep) the record is not orphaned.
///
/// # Errors
/// A file or systemd error.
pub fn orphaned<S: Systemd>(state_dir: &Path, systemd: &S) -> Result<bool, Error> {
    if read(state_dir)?.is_none() {
        return Ok(false);
    }
    let lock = lock_file(state_dir)?;
    if !try_lock_settled(&lock).map_err(io_at(&state_dir.join(LOCK_FILE)))? {
        return Ok(false);
    }
    let timer = systemd.properties(Scope::User, REVERT_TIMER)?;
    let service = systemd.properties(Scope::User, REVERT_SERVICE)?;
    Ok(timer.sub_state != "waiting" && !running(&service.active_state))
}

fn running(active_state: &str) -> bool {
    matches!(
        active_state,
        "active" | "activating" | "deactivating" | "reloading"
    )
}

fn waiting<S: Systemd>(systemd: &S) -> Result<bool, Error> {
    Ok(systemd.properties(Scope::User, REVERT_TIMER)?.sub_state == "waiting")
}

/// Stops the timer when it still waits. A timer that fired between the look and the stop is no failure: its revert
/// waits for the lock, and then finds no record.
fn stop_timer<S: Systemd>(systemd: &S) -> Result<(), Error> {
    if waiting(systemd)?
        && let Err(e) = systemd.action(Scope::User, Action::Stop, REVERT_TIMER)
        && waiting(systemd)?
    {
        return Err(e.into());
    }
    Ok(())
}

/// How long a revert waits for kanata over TCP.
#[derive(Debug, Clone)]
pub struct Waits {
    /// For the link to say kanata answered `Hello`.
    pub connect: Duration,
    /// The `timeout_ms` of the `Reload` (ADR 0003).
    pub reload: Duration,
    /// For the reload's answer, past `reload`.
    pub answer: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(5),
            reload: Duration::from_secs(5),
            answer: Duration::from_secs(5),
        }
    }
}

/// What a revert did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reverted {
    /// There was no record: nothing was done.
    NothingPending,
    /// The previous config is back and the record is gone.
    Reverted,
}

/// `kanata-gui-ctl revert`: puts back what the record in `state_dir` holds (ADR 0012, "kanata-gui-ctl"). With no record it
/// does nothing, touches neither the bus nor the directory, and succeeds. With one, under the lock, it stops the timer
/// when it still waits, writes the previous active.kbd (and unit file, then `daemon-reload`), puts the previous preset
/// back in `state.toml`, brings kanata back, and removes the record. `connect` makes a link to kanata's port on
/// 127.0.0.1, called only for a reload.
///
/// kanata comes back as it was: a unit that was not active before the apply is stopped; a unit that is not active now
/// (the emergency exit, a stop by the user) stays stopped; otherwise it is restarted for a restart-class change or a
/// restored unit file, and reloaded for a reload-class change, with a restart when the reload fails.
///
/// # Errors
/// The first step that failed; the record stays, so the next session reverts again.
pub fn revert<S: Systemd, L: KanataLink>(
    state_dir: &Path,
    systemd: &S,
    connect: impl FnOnce(u16) -> L,
    waits: &Waits,
) -> Result<Reverted, Error> {
    if read(state_dir)?.is_none() {
        return Ok(Reverted::NothingPending);
    }
    let lock = lock_file(state_dir)?;
    lock.lock().map_err(io_at(&state_dir.join(LOCK_FILE)))?;
    // a revert that held the lock meanwhile may have done it
    let Some(record) = read(state_dir)? else {
        return Ok(Reverted::NothingPending);
    };
    stop_timer(systemd)?;
    put_back(&record.active, record.previous_text.as_deref())?;
    if let Some(unit) = &record.unit {
        put_back(&unit.path, unit.previous_text.as_deref())?;
        systemd.daemon_reload(Scope::User)?;
    }
    let mut state = Slot::<State>::open(state_dir);
    let mut previous = state.value().clone();
    previous.active_preset.clone_from(&record.previous_preset);
    state.set(previous).map_err(Error::State)?;
    bring_back(systemd, &record, connect, waits)?;
    remove(&state_dir.join(RECORD_FILE))?;
    Ok(Reverted::Reverted)
}

/// Writes `text` over `path` atomically, or removes the file when there was none.
fn put_back(path: &Path, text: Option<&str>) -> Result<(), Error> {
    match text {
        Some(text) => fsutil::write_atomic(path, text.as_bytes()).map_err(io_at(path)),
        None => remove(path),
    }
}

fn bring_back<S: Systemd, L: KanataLink>(
    systemd: &S,
    record: &Record,
    connect: impl FnOnce(u16) -> L,
    waits: &Waits,
) -> Result<(), Error> {
    let state = systemd.properties(Scope::User, UNIT_NAME)?.active_state;
    let up = running(&state);
    if !record.was_active {
        if up {
            systemd.action(Scope::User, Action::Stop, UNIT_NAME)?;
        }
        return Ok(());
    }
    if state == "failed" {
        // the new config did not start (ADR 0012, apply step 4): the old one runs again, after the start limit too
        systemd.action(Scope::User, Action::ResetFailed, UNIT_NAME)?;
        systemd.action(Scope::User, Action::Restart, UNIT_NAME)?;
        return Ok(());
    }
    if !up {
        return Ok(());
    }
    let reloaded = record.class == Class::Reload
        && record.unit.is_none()
        && reload(&connect(record.port), waits);
    if !reloaded {
        systemd.action(Scope::User, Action::Restart, UNIT_NAME)?;
    }
    Ok(())
}

/// Sends `Reload` once the link is up; whether kanata answered that it runs the file again.
fn reload(link: &impl KanataLink, waits: &Waits) -> bool {
    let deadline = Instant::now() + waits.connect;
    loop {
        match link
            .events()
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(Event::Connected { .. }) => break,
            Ok(Event::TooOld { .. })
            | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return false;
            }
            Ok(_) => {}
        }
    }
    link.send(Command::Reload {
        timeout: waits.reload,
    });
    let deadline = Instant::now() + waits.reload + waits.answer;
    loop {
        match link
            .events()
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(Event::ReloadDone(outcome)) => return outcome == ReloadOutcome::Ok,
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
        }
    }
}
