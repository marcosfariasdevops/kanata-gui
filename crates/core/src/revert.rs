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
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::fsutil;
use crate::instance::InstanceId;
use crate::kanata::tcp::{Command, Event, KanataLink, ReloadOutcome};
use crate::preset::Preset;
use crate::service::{
    Action, LEGACY_UNIT_NAME, REVERT_SERVICE, REVERT_TIMER, Scope, Systemd, SystemdError,
    TransientTimer, unit_name,
};
use crate::settings::{Problem, Slot, State};
use crate::store::{self, Kind, Store};
use crate::text_preset;

#[cfg(test)]
mod tests;

/// The record's file in the state directory, next to active.kbd.
pub const RECORD_FILE: &str = "pending-revert.toml";
/// The marker Keep and a revert leave in the state directory, naming the record they answered and how (ADR 0025).
pub const OUTCOME_FILE: &str = "last-outcome.toml";
/// The largest record file, written or read: the previous active.kbd, the unit and the trial, with room to spare. A record
/// over it is not written, so one is never left that cannot be read.
pub const MAX_RECORD_BYTES: usize = 8 << 20;
/// The lock Keep and a revert take, in the same directory.
pub const LOCK_FILE: &str = "pending-revert.lock";
/// Where the packages install `kanata-gui-ctl` (`kanata-gui-common`, ADR 0015).
pub const CTL_PATH: &str = "/usr/libexec/kanata-gui/kanata-gui-ctl";

/// The record's format; a record of a newer one is not read. Version 2 names its instance (ADR 0029); a version 1 record is
/// the single unit's from before it, and is still read and reverted as that.
const VERSION: i64 = 2;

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

/// What kind of preset a [`Trial`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrialKind {
    /// `content` is an app preset's JSON.
    App,
    /// `content` is a text preset's text.
    Text,
}

/// The largest `content` a [`Trial`] is read with: a text preset's limit, which an app preset's JSON stays far below.
pub const MAX_TRIAL_BYTES: usize = text_preset::MAX_BYTES;

/// The preset a change has on trial, which Keep saves (ADR 0025): the edited app preset or the draft of a text preset.
/// It lives in the record so that any session, not only the one that applied, can keep it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    /// The preset's name in the store.
    pub name: String,
    pub kind: TrialKind,
    /// The preset's JSON (an app preset) or its text (a text preset).
    pub content: String,
}

/// What the store holds under a trial's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A preset of the trial's kind: Keep saves over it.
    Present,
    /// None: it was renamed or deleted since the apply, and Keep does not bring it back.
    Missing,
}

impl Trial {
    /// Whether Keep can save this trial in `store`, before anything is touched: an app preset must parse at a schema this
    /// build reads, and the name must not be taken by a preset of the other kind.
    ///
    /// # Errors
    /// The reason it cannot: invalid content, a schema too new, or a name the other kind has.
    pub fn check(&self, store: &Store) -> Result<Target, String> {
        if self.kind == TrialKind::App {
            store::parse_app(&self.name, self.content.as_bytes()).map_err(|e| e.to_string())?;
        }
        let entries = store.list().map_err(|e| e.to_string())?;
        Ok(match entries.into_iter().find(|e| e.name == self.name) {
            None => Target::Missing,
            Some(e) if (e.kind == Kind::App) == (self.kind == TrialKind::App) => Target::Present,
            Some(_) => return Err(store::Error::NameTaken(self.name.clone()).to_string()),
        })
    }

    /// The edited app preset `preset`, named `name`.
    ///
    /// # Errors
    /// [`Error::Record`] when it cannot be written as JSON.
    pub fn app(name: &str, preset: &Preset) -> Result<Self, Error> {
        Ok(Self {
            name: name.to_owned(),
            kind: TrialKind::App,
            content: serde_json::to_string(preset).map_err(|e| Error::Record {
                path: PathBuf::from(RECORD_FILE),
                reason: e.to_string(),
            })?,
        })
    }

    /// The draft `text` of the text preset `name`.
    #[must_use]
    pub fn text(name: &str, text: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind: TrialKind::Text,
            content: text.to_owned(),
        }
    }

    /// Saves it in `store`, as Keep does: an app preset is read back through the store's schema steps, so one of a schema
    /// this build does not know is refused and the stored preset stays as it was.
    ///
    /// # Errors
    /// The store's: an invalid name or content, a schema too new, a name the other kind has, or a file error.
    pub fn save(&self, store: &Store) -> Result<(), store::Error> {
        match self.kind {
            TrialKind::App => {
                let preset = store::parse_app(&self.name, self.content.as_bytes())?;
                store.save(&self.name, &preset)
            }
            TrialKind::Text => store.save_text(&self.name, &self.content),
        }
    }
}

/// Everything a revert needs (ADR 0012, "The record"), and what Keep saves (ADR 0025).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The instance the change is on (ADR 0029); `None` in a version 1 record, which is the single unit's from before the
    /// instances.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<InstanceId>,
    /// The absolute path of the instance's active file.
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
    /// Names the apply, so that a session whose record went can learn how it ended ([`outcome`]). Empty in a record
    /// written before it existed.
    #[serde(default)]
    pub id: String,
    /// The port kanata listened on before the apply.
    pub port: u16,
    /// The instance's port drop-in before the apply, when the apply changed it (in a version 1 record, the unit file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<UnitBackup>,
    /// The preset on trial, when the change has one to save (an edited app preset, the draft of a text preset; a switch
    /// of the active preset has none, the stored preset is what runs). Kept as a raw TOML value so that a revert never
    /// depends on it: a build that does not understand it still reverts. Read it with [`Record::trial`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<toml::Value>,
}

impl Record {
    /// The unit the change is on: its instance's, or the single unit of a version 1 record.
    #[must_use]
    pub fn unit_name(&self) -> String {
        self.instance
            .map_or_else(|| LEGACY_UNIT_NAME.to_owned(), unit_name)
    }

    /// Puts `trial` in the record.
    ///
    /// # Errors
    /// [`Error::Record`] when it cannot be written as TOML.
    pub fn with_trial(mut self, trial: Option<&Trial>) -> Result<Self, Error> {
        self.trial = trial
            .map(toml::Value::try_from)
            .transpose()
            .map_err(|e| Error::Record {
                path: PathBuf::from(RECORD_FILE),
                reason: e.to_string(),
            })?;
        Ok(self)
    }

    /// The preset on trial, `None` when the record has none.
    ///
    /// # Errors
    /// The reason it is not understood: a kind or a key this build does not know (a newer build wrote it), or a content
    /// over [`MAX_TRIAL_BYTES`]. Keep then refuses and saves nothing.
    pub fn trial(&self) -> Result<Option<Trial>, String> {
        let Some(value) = &self.trial else {
            return Ok(None);
        };
        let trial: Trial = value.clone().try_into().map_err(|e| e.to_string())?;
        if trial.content.len() > MAX_TRIAL_BYTES {
            return Err("the preset on trial is too large".to_owned());
        }
        Ok(Some(trial))
    }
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
    let text = match read_capped(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_at(&path)(e)),
    };
    let bad = |reason: String| Error::Record {
        path: path.clone(),
        reason,
    };
    let mut table: toml::Table = toml::from_str(&text).map_err(|e| bad(e.to_string()))?;
    let version = match table.remove("version").and_then(|v| v.as_integer()) {
        Some(version @ 1..=VERSION) => version,
        Some(found) if found > VERSION => {
            return Err(bad(format!(
                "version {found} is newer than this build's {VERSION}"
            )));
        }
        _ => return Err(bad("no valid version".to_owned())),
    };
    let record: Record = table.try_into().map_err(|e| bad(e.to_string()))?;
    // a version 2 record always names its instance; only a version 1 record is the single unit's
    if version > 1 && record.instance.is_none() {
        return Err(bad("the record names no instance".to_owned()));
    }
    Ok(Some(record))
}

/// Reads the record file, at most [`MAX_RECORD_BYTES`] of it.
fn read_capped(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    let limit = u64::try_from(MAX_RECORD_BYTES).unwrap_or(u64::MAX);
    File::open(path)?
        .take(limit.saturating_add(1))
        .read_to_string(&mut text)?;
    if text.len() > MAX_RECORD_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the record is too large",
        ));
    }
    Ok(text)
}

/// A name for an apply: the time and the process, so that two applies never share one.
#[must_use]
pub fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{nanos:x}-{:x}", std::process::id())
}

/// How a record ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Kept,
    Reverted,
}

#[derive(Serialize, Deserialize)]
struct Marker {
    id: String,
    outcome: Outcome,
}

/// How the record named `id` ended, when the last Keep or revert was about it: a session whose record went learns
/// whether its change was kept or reverted, whoever answered (ADR 0025). `None` when the marker is not there, is of
/// another record, or cannot be read: the answer is unknown.
#[must_use]
pub fn outcome(state_dir: &Path, id: &str) -> Option<Outcome> {
    if id.is_empty() {
        return None;
    }
    let text = read_capped(&state_dir.join(OUTCOME_FILE)).ok()?;
    let marker: Marker = toml::from_str(&text).ok()?;
    (marker.id == id).then_some(marker.outcome)
}

/// Leaves the marker for `record`, inside the lock and before the record is removed.
fn note_outcome(state_dir: &Path, record: &Record, outcome: Outcome) {
    if record.id.is_empty() {
        return;
    }
    let marker = Marker {
        id: record.id.clone(),
        outcome,
    };
    // why: the marker only tells other sessions how it ended; without it they say they do not know, and the answer
    // itself must not fail for it
    if let Ok(body) = toml::to_string(&marker) {
        fsutil::write_atomic(&state_dir.join(OUTCOME_FILE), body.as_bytes()).ok();
    }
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
    let text = format!("version = {VERSION}\n{body}");
    if text.len() > MAX_RECORD_BYTES {
        return Err(Error::Record {
            path,
            reason: "the record is too large".to_owned(),
        });
    }
    fsutil::write_atomic(&path, text.as_bytes()).map_err(io_at(&path))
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

/// Takes the lock, waiting for its holder.
fn take(state_dir: &Path) -> Result<Lock, Error> {
    let file = lock_file(state_dir)?;
    file.lock().map_err(io_at(&state_dir.join(LOCK_FILE)))?;
    Ok(Lock { file })
}

/// Takes the lock when nobody holds it; `None` when someone does.
fn try_take(state_dir: &Path) -> Result<Option<Lock>, Error> {
    let file = lock_file(state_dir)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Lock { file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(io_at(&state_dir.join(LOCK_FILE))(e)),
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// The timer is stopped and the record removed: the new config stays, and the preset on trial is saved.
    Kept,
    /// As `Kept`, but the preset on trial could not be saved (the reason): it runs and is not stored.
    KeptUnsaved(String),
    /// The record's preset on trial is not understood (the reason): nothing was kept, the timer still runs and the
    /// user can still Revert, so no config is lost.
    Refused(String),
    /// There was no record.
    NothingPending,
    /// A revert holds the lock: it runs, and the change is being reverted.
    Reverting,
}

/// Keep without saving a preset on trial: stops the timer and removes the record.
///
/// # Errors
/// As [`keep_saving`].
pub fn keep<S: Systemd>(state_dir: &Path, systemd: &S) -> Result<Kept, Error> {
    keep_with(state_dir, systemd, None)
}

/// Keep: under the lock, without waiting for it, checks the record's preset on trial against `store`, stops the timer,
/// saves the trial and removes the record, leaving the marker of how it ended ([`outcome`]). The record is the one place
/// Keep reads the trial from, so a session that did not apply the change keeps it as the one that did.
/// - A trial this build does not understand, or cannot save (a schema too new, a name the other kind has), is refused
///   **before** the timer is touched: the record and the timer stay and Revert still works, so no config is lost.
/// - A preset renamed or deleted since the apply is not saved again; the config stays and the result says so
///   (`Kept::KeptUnsaved`). So does a save that fails.
/// - A crash between the timer and the removal leaves a record without a timer, which the next session reverts.
///
/// # Errors
/// A systemd or file error; the record stays and the timer may still fire.
pub fn keep_saving<S: Systemd>(
    state_dir: &Path,
    systemd: &S,
    store: &Store,
) -> Result<Kept, Error> {
    keep_with(state_dir, systemd, Some(store))
}

fn keep_with<S: Systemd>(
    state_dir: &Path,
    systemd: &S,
    store: Option<&Store>,
) -> Result<Kept, Error> {
    if read(state_dir)?.is_none() {
        return Ok(Kept::NothingPending);
    }
    let Some(_lock) = try_take(state_dir)? else {
        return Ok(Kept::Reverting);
    };
    let Some(record) = read(state_dir)? else {
        return Ok(Kept::NothingPending);
    };
    let trial = if store.is_some() {
        match record.trial() {
            Ok(trial) => trial,
            Err(reason) => return Ok(Kept::Refused(reason)),
        }
    } else {
        None
    };
    let target = match (&trial, store) {
        (Some(trial), Some(store)) => match trial.check(store) {
            Ok(target) => Some(target),
            Err(reason) => return Ok(Kept::Refused(reason)),
        },
        _ => None,
    };
    stop_timer(systemd)?;
    let saved = match (&trial, store, target) {
        (Some(trial), Some(store), Some(Target::Present)) => {
            trial.save(store).map_err(|e| e.to_string())
        }
        (Some(_), _, _) => {
            Err("the preset was renamed or deleted meanwhile, so it was not saved".to_owned())
        }
        _ => Ok(()),
    };
    note_outcome(state_dir, &record, Outcome::Kept);
    remove(&state_dir.join(RECORD_FILE))?;
    Ok(match saved {
        Ok(()) => Kept::Kept,
        Err(reason) => Kept::KeptUnsaved(reason),
    })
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
///
/// Dropping it unlocks before it closes the file: a flock belongs to the open file description, which a process another
/// thread forks shares until its exec closes it, so closing alone would leave the lock held for that moment.
/// The unlock releases it for every copy.
pub struct Lock {
    file: File,
}

impl Drop for Lock {
    fn drop(&mut self) {
        // why: unlocking fails only on a descriptor that is not open, and closing it releases the lock all the same
        self.file.unlock().ok();
    }
}

/// Takes the lock, waiting for a revert that holds it.
///
/// # Errors
/// [`Error::Io`] when the lock file cannot be made or locked.
pub fn lock(state_dir: &Path) -> Result<Lock, Error> {
    fsutil::ensure_private_dir(state_dir).map_err(io_at(state_dir))?;
    take(state_dir)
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
    let Some(_lock) = try_take(state_dir)? else {
        return Ok(false);
    };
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
/// when it still waits, writes the previous active file (and drop-in, then `daemon-reload`) of the record's instance, puts
/// that instance's previous preset back in `state.toml`, brings that instance back, and removes the record. A version 1
/// record is the single unit's: its `active.kbd`, `active_preset` and `kanata-gui-kanata.service` (ADR 0029). `connect`
/// makes a link to kanata's port on 127.0.0.1, called only for a reload.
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
    let _lock = take(state_dir)?;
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
    previous.set_active(
        record.instance.unwrap_or_default(),
        record.previous_preset.clone(),
    );
    state.set(previous).map_err(Error::State)?;
    bring_back(systemd, &record, connect, waits)?;
    note_outcome(state_dir, &record, Outcome::Reverted);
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
    let unit = record.unit_name();
    let state = systemd.properties(Scope::User, &unit)?.active_state;
    let up = running(&state);
    if !record.was_active {
        if up {
            systemd.action(Scope::User, Action::Stop, &unit)?;
        }
        return Ok(());
    }
    if state == "failed" {
        // the new config did not start (ADR 0012, apply step 4): the old one runs again, after the start limit too
        systemd.action(Scope::User, Action::ResetFailed, &unit)?;
        systemd.action(Scope::User, Action::Restart, &unit)?;
        return Ok(());
    }
    if !up {
        return Ok(());
    }
    let reloaded = record.class == Class::Reload
        && record.unit.is_none()
        && reload(&connect(record.port), waits);
    if !reloaded {
        systemd.action(Scope::User, Action::Restart, &unit)?;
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
