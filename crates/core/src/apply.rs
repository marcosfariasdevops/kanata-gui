//! Applying an edited preset with a revert countdown (#21, #65; [ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)).
//!
//! [`apply`] generates the preset's config, writes it as a candidate next to the active file and runs `kanata --check` on
//! it, holding the revert lock from the look for a pending record on. When the check passes it writes the revert record
//! with what the active file and the unit file held, renames the candidate over the active file, makes the revert timer and only
//! then lets go of the lock: a second apply never records an unconfirmed config as the previous one, and a session that
//! starts meanwhile never takes the record for one whose timer was lost. When the timer cannot be made, the
//! previous text goes back, the record is removed and kanata is not touched. Then the unit is started or restarted and
//! the call waits for kanata's layer, as a start does ([`crate::activate`]); a unit that fails, or a kanata that does
//! not answer, is reverted at once.
//!
//! A change is reload-class when the unit runs, the config it replaces is the app's own generated one with the same
//! device options as the new one, and kanata was not reloaded from elsewhere since the last apply (ADR 0003, "Reload
//! or restart"): kanata then reloads the file over its port and the call waits for `ReloadResult`. Anything else is
//! restart-class, the safe default: a text preset, whose `defcfg` the app does not parse, a changed device option, an
//! unexpected `ConfigFileReload` or a kanata that was started on another file, a unit that is not running. A reload
//! kanata refuses, does not answer, or a kanata that dies after it is reverted at once, like a unit that does not start.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use crate::activate::{
    self, Activated, JOURNAL_LINES, Setup, active_file, port_in_use, unit_spec, wait_for_layer,
};
use crate::check::{self, CheckOutcome};
use crate::fsutil;
use crate::kanata::tcp::{Command, Event, KanataLink, ReloadOutcome};
use crate::kbd;
use crate::preset::Preset;
use crate::revert::{self, Class, RECORD_FILE, Record, Trial, UnitBackup, Waits};
use crate::service::{
    Service, Status, Systemd, UinputAccess, UnitSpec, dropin_text, template_text,
};
use crate::store::Loaded;
use crate::text::{self, Message};

/// The countdown the user is shown before an unanswered change is reverted.
pub const COUNTDOWN: Duration = Duration::from_secs(20);

/// What an apply needs besides the start's [`Setup`].
#[derive(Debug, Clone)]
pub struct Countdown {
    /// `kanata-gui-ctl`, as the user manager runs it.
    pub ctl: PathBuf,
    /// The countdown shown; a restart-class change's timer is longer ([`Class::timer_length`]).
    pub length: Duration,
    /// How long a reload, and a revert's, waits on kanata.
    pub waits: Waits,
    /// The file named by the last `ConfigFileReload` the app heard since the last apply, if any. kanata reloads only
    /// the files the app asked for, so any other path means someone moved kanata's current config (ADR 0003): the
    /// apply restarts instead of reloading.
    pub last_reload: Option<String>,
    /// Whether the app wrote the active file: the preset the unit runs is an app preset, not a text one. The decision does
    /// not read that out of the text, which a text preset can imitate.
    pub previous_generated: bool,
    /// Whether the record carries the preset on trial, for Keep to save from any session (ADR 0025): an edited app
    /// preset or the draft of a text preset. A switch of the active preset runs the stored one, which has nothing to save.
    pub save_trial: bool,
}

/// Why an apply failed.
#[derive(Debug)]
pub enum Error {
    /// An earlier change waits for Keep or Revert (ADR 0012, apply step 5); nothing was written.
    Pending,
    /// The start's own failures before the unit is touched: the config, the check, the port; the active file is unchanged.
    Activate(activate::Error),
    /// The record or the timer could not be made; the active file is as it was and kanata was not touched.
    Revert(revert::Error),
    /// The change went live but kanata did not come up on it, and it was reverted.
    Reverted(activate::Error),
    /// The change went live, kanata did not come up on it, and the revert failed too: the timer or the next session
    /// tries again.
    RevertFailed {
        cause: Box<activate::Error>,
        revert: Box<revert::Error>,
    },
}

impl Error {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Pending => Message::ApplyPending,
            Self::Activate(e) => e.message(),
            Self::Revert(e) => Message::ApplyRevertFailed {
                detail: e.to_string(),
            },
            Self::Reverted(cause) => Message::ApplyReverted {
                detail: text::english(&cause.message()),
            },
            Self::RevertFailed { revert, .. } => Message::ApplyRevertFailed {
                detail: revert.to_string(),
            },
        }
    }
}

// why: for a log; what the user reads is `Error::message`
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&text::english(&self.message()))
    }
}

impl std::error::Error for Error {}

impl From<activate::Error> for Error {
    fn from(e: activate::Error) -> Self {
        Self::Activate(e)
    }
}

impl From<revert::Error> for Error {
    fn from(e: revert::Error) -> Self {
        Self::Revert(e)
    }
}

pub(crate) mod defcfg;

/// Whether a reload is enough to bring `new` in over `previous`, the text of the active file.
fn reload_is_enough(
    previous: Option<&str>,
    previous_generated: bool,
    new: &str,
    last_reload: Option<&str>,
    active: &Path,
) -> bool {
    // only a config the app wrote has a defcfg it parsed (kanata allows one); a text preset's is not read, even when
    // its text holds the app's block
    let Some(previous) = previous.filter(|p| previous_generated && kbd::is_generated(p)) else {
        return false;
    };
    last_reload.is_none_or(|path| Path::new(path) == active)
        && defcfg::device_options(previous) == defcfg::device_options(new)
}

/// What a kanata's command line says about the config it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunningConfig {
    /// It was started on this file: the first value of `--cfg` (or `-c`).
    File(PathBuf),
    /// The command line names none: kanata looks for its own default config, which is not the active file.
    Default,
    /// The command line could not be read (no such process, another pid namespace): nothing is known.
    Unknown,
}

/// The config a kanata was started with, from `/proc/<pid>/cmdline`'s text: arguments separated by NUL, the first
/// of which is the program. Reads `--cfg X`, `--cfg=X`, `-c X`, `-cX` and `-c=X`.
#[must_use]
pub fn config_of_cmdline(cmdline: &[u8]) -> RunningConfig {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let file = |v: &[u8]| RunningConfig::File(PathBuf::from(OsStr::from_bytes(v)));
    let mut args = cmdline.split(|&b| b == 0).filter(|a| !a.is_empty()).skip(1);
    while let Some(arg) = args.next() {
        if arg == b"--cfg" || arg == b"-c" {
            return args.next().map_or(RunningConfig::Default, file);
        }
        if let Some(v) = arg.strip_prefix(b"--cfg=") {
            return file(v);
        }
        if let Some(v) = arg.strip_prefix(b"-c").filter(|_| !arg.starts_with(b"--")) {
            return file(v.strip_prefix(b"=").unwrap_or(v));
        }
    }
    RunningConfig::Default
}

/// The config the process `pid` runs, read from `proc_root` (`/proc`): what kanata was started with, which
/// kanata's protocol cannot be asked (it only announces a reload).
#[must_use]
pub fn running_config(proc_root: &Path, pid: u32) -> RunningConfig {
    fs::read(proc_root.join(pid.to_string()).join("cmdline"))
        .map_or(RunningConfig::Unknown, |text| config_of_cmdline(&text))
}

/// The text of `path`, or `None` when there is no file.
fn previous(path: &Path) -> Result<Option<String>, activate::Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(activate::Error::Io(e)),
    }
}

/// Runs `preset`, named `name`, with a revert countdown. `active` is the active preset before the apply, which a revert
/// puts back. `connect` makes the app's link to kanata on a port; the link to the new kanata is returned. Blocks for up
/// to `setup.wait` plus systemd's time: call it off the UI thread.
///
/// # Errors
/// See [`Error`].
#[expect(
    clippy::too_many_arguments,
    reason = "the start's parts and the countdown's; a struct would only name them again"
)]
pub fn apply<S: Systemd, T: Systemd, L: KanataLink>(
    name: &str,
    preset: &Preset,
    active: Option<&str>,
    service: &Service<S>,
    systemd: &T,
    connect: impl Fn(u16) -> L,
    setup: &Setup,
    countdown: &Countdown,
    uinput: &UinputAccess,
) -> Result<(Activated, L), Error> {
    let config = kbd::generate_for(preset, &setup.devices).map_err(activate::Error::from)?;
    let trial = countdown
        .save_trial
        .then(|| Trial::app(name, preset))
        .transpose()?;
    apply_config(
        name,
        &config,
        true,
        trial.as_ref(),
        active,
        service,
        systemd,
        connect,
        setup,
        countdown,
        uinput,
    )
}

/// Runs the stored preset `loaded`, named `name`, with a revert countdown: the switch of the active preset. An app preset is
/// generated as [`apply`] does; a text preset's text is run as it is and is always a restart, since its `defcfg` is
/// not read (ADR 0003).
///
/// # Errors
/// See [`Error`].
#[expect(
    clippy::too_many_arguments,
    reason = "the start's parts and the countdown's; a struct would only name them again"
)]
pub fn apply_loaded<S: Systemd, T: Systemd, L: KanataLink>(
    name: &str,
    loaded: &Loaded,
    active: Option<&str>,
    service: &Service<S>,
    systemd: &T,
    connect: impl Fn(u16) -> L,
    setup: &Setup,
    countdown: &Countdown,
    uinput: &UinputAccess,
) -> Result<(Activated, L), Error> {
    match loaded {
        Loaded::App(preset) => apply(
            name, preset, active, service, systemd, connect, setup, countdown, uinput,
        ),
        Loaded::Text(_) if setup.devices.claims() => Err(activate::Error::TextWhileClaimed.into()),
        Loaded::Text(text) => apply_config(
            name,
            text,
            false,
            countdown
                .save_trial
                .then(|| Trial::text(name, text))
                .as_ref(),
            active,
            service,
            systemd,
            connect,
            setup,
            countdown,
            uinput,
        ),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the start's parts and the countdown's; a struct would only name them again"
)]
fn apply_config<S: Systemd, T: Systemd, L: KanataLink>(
    name: &str,
    config: &str,
    generated: bool,
    trial: Option<&Trial>,
    active: Option<&str>,
    service: &Service<S>,
    systemd: &T,
    connect: impl Fn(u16) -> L,
    setup: &Setup,
    countdown: &Countdown,
    uinput: &UinputAccess,
) -> Result<(Activated, L), Error> {
    if trial.is_some_and(|t| t.content.len() > revert::MAX_TRIAL_BYTES) {
        // refused before anything is written: Keep could not read it back
        return Err(revert::Error::Record {
            path: PathBuf::from(RECORD_FILE),
            reason: "the preset on trial is too large".to_owned(),
        }
        .into());
    }
    let state_dir = &setup.state_dir;
    // held from the look at the record until the timer exists (revert::Lock): a second apply or a session that starts
    // meanwhile sees either no record or one with its timer
    let lock = revert::lock(state_dir)?;
    if revert::read(state_dir)?.is_some() {
        return Err(Error::Pending);
    }
    let status = service.status().map_err(activate::Error::from)?;
    let running = matches!(
        status,
        Status::Running | Status::Starting | Status::Stopping
    );
    if !running && port_in_use(setup.port) {
        return Err(activate::Error::PortTaken(setup.port).into());
    }
    fsutil::ensure_private_dir(state_dir).map_err(activate::Error::Io)?;
    let target = state_dir.join(active_file(setup.instance));
    let staged = fsutil::stage(&target, config.as_bytes()).map_err(activate::Error::Io)?;
    if let CheckOutcome::Invalid { diagnostics } =
        check::check_file(&setup.kanata, staged.path()).map_err(activate::Error::Io)?
    {
        return Err(activate::Error::Check { diagnostics }.into());
    }
    activate::check_devices(state_dir, setup.instance, config)?;
    let previous_text = previous(&target)?;
    // a text preset's defcfg is not read either: switching to one restarts
    let by_reload = running
        && generated
        && reload_is_enough(
            previous_text.as_deref(),
            countdown.previous_generated,
            config,
            countdown.last_reload.as_deref(),
            &target,
        );
    let spec = unit_spec(setup);
    let (class, unit) = classify(service, &spec, by_reload)?;
    let record = Record {
        instance: Some(setup.instance),
        active: target.clone(),
        previous_text,
        previous_preset: active.map(str::to_owned),
        was_active: running,
        class,
        id: revert::new_id(),
        port: setup.port,
        unit,
        trial: None,
    }
    .with_trial(trial)?;
    revert::write(state_dir, &record)?;
    if let Err(e) = staged.commit() {
        undo(state_dir, &record);
        return Err(activate::Error::Io(e).into());
    }
    let length = class.timer_length(countdown.length);
    if let Err(e) = revert::schedule(systemd, &countdown.ctl, state_dir, length) {
        undo(state_dir, &record);
        return Err(e.into());
    }
    drop(lock);
    let live = match class {
        Class::Reload => {
            let link = connect(setup.port);
            reload(service, &link, setup.wait, &countdown.waits).map(|answer| (answer, link))
        }
        Class::Restart => if running {
            service.restart(&spec, uinput)
        } else {
            service.start(&spec, uinput)
        }
        .map_err(activate::Error::from)
        .and_then(|()| {
            let link = connect(setup.port);
            wait_for_layer(service, &link, setup.wait).map(|answer| (answer, link))
        }),
    };
    match live {
        Ok(((version, layer), link)) => Ok((
            Activated {
                preset: name.to_owned(),
                version,
                layer,
            },
            link,
        )),
        Err(cause) => match revert::revert(state_dir, systemd, &connect, &countdown.waits) {
            Ok(_) => Err(Error::Reverted(cause)),
            Err(revert) => Err(Error::RevertFailed {
                cause: Box::new(cause),
                revert: Box::new(revert),
            }),
        },
    }
}

/// The class of the change and what it backs up. A reload needs `reload_ok`, a template and an instance drop-in that
/// already say what `spec` would write: a changed port or binary rewrites them and restarts (ADR 0003). A reload leaves the
/// unit files alone, a restart may rewrite them. The backup is the instance's drop-in, the one unit file a change on trial
/// owns; the template holds the binary, which is no trial change (ADR 0029).
fn classify<S: Systemd>(
    service: &Service<S>,
    spec: &UnitSpec,
    reload_ok: bool,
) -> Result<(Class, Option<UnitBackup>), activate::Error> {
    let path = service.dropin_path();
    let current = previous(&path)?;
    let template = previous(&service.unit_path())?;
    if reload_ok
        && current.as_deref() == Some(dropin_text(spec.port).as_str())
        && template.is_some()
        && template == template_text(spec).ok()
    {
        return Ok((Class::Reload, None));
    }
    let unit = UnitBackup {
        previous_text: current,
        path,
    };
    Ok((Class::Restart, Some(unit)))
}

/// Reloads kanata over `link`, which is new: waits for `Hello`, sends `Reload`, waits for `ReloadResult` and then for
/// the layer kanata runs. A reload kanata refused or did not answer, or a kanata that went away after it, is an error.
fn reload<S: Systemd>(
    service: &Service<S>,
    link: &impl KanataLink,
    wait: Duration,
    waits: &Waits,
) -> Result<(String, String), activate::Error> {
    let no_answer = || -> Result<activate::Error, activate::Error> {
        Ok(activate::Error::NoAnswer {
            status: service.status()?,
            journal: service.journal_or_reason(JOURNAL_LINES),
        })
    };
    let next = |deadline: Instant| {
        link.events()
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
    };
    let deadline = Instant::now() + wait;
    let version = loop {
        match next(deadline) {
            Ok(Event::Connected { version, .. }) => break version,
            Ok(Event::TooOld { version }) => return Err(activate::Error::TooOld { version }),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(no_answer()?);
            }
        }
    };
    link.send(Command::Reload {
        timeout: waits.reload,
    });
    let deadline = Instant::now() + waits.reload + waits.answer;
    loop {
        match next(deadline) {
            Ok(Event::ReloadDone(ReloadOutcome::Ok)) => break,
            Ok(Event::ReloadDone(ReloadOutcome::Failed { msg })) => {
                return Err(activate::Error::ReloadRefused { detail: msg });
            }
            Ok(Event::ReloadDone(ReloadOutcome::Unknown)) => {
                return Err(activate::Error::ReloadRefused {
                    detail: "no answer to the reload".to_owned(),
                });
            }
            Ok(Event::Disconnected)
            | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(no_answer()?);
            }
            Ok(_) => {}
        }
    }
    // kanata may die just after the reload: what it says now is the proof that it runs the new config
    link.send(Command::RequestCurrentLayerName);
    let deadline = Instant::now() + wait;
    loop {
        match next(deadline) {
            Ok(Event::CurrentLayerName { name }) => return Ok((version, name)),
            Ok(Event::Disconnected)
            | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(no_answer()?);
            }
            Ok(_) => {}
        }
    }
}

/// Puts the active file back and removes the record, for an apply that stopped before its timer existed.
fn undo(state_dir: &Path, record: &Record) {
    // why: best effort on a path that already failed; a record left behind is reverted by the next session
    let _ = match &record.previous_text {
        Some(text) => fsutil::write_atomic(&record.active, text.as_bytes()),
        None => fs::remove_file(&record.active),
    };
    // why: as above
    let _ = fs::remove_file(state_dir.join(RECORD_FILE));
}

#[cfg(test)]
mod tests;
