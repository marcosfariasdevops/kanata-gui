//! Applying an edited preset with a revert countdown (#21, #65; [ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)).
//!
//! [`apply`] generates the preset's config, writes it as a candidate next to active.kbd and runs `kanata --check` on
//! it, holding the revert lock from the look for a pending record on. When the check passes it writes the revert record
//! with what active.kbd and the unit file held, renames the candidate over active.kbd, makes the revert timer and only
//! then lets go of the lock: a second apply never records an unconfirmed config as the previous one, and a session that
//! starts meanwhile never takes the record for one whose timer was lost. When the timer cannot be made, the
//! previous text goes back, the record is removed and kanata is not touched. Then the unit is started or restarted and
//! the call waits for kanata's layer, as a start does ([`crate::activate`]); a unit that fails, or a kanata that does
//! not answer, is reverted at once.
//!
//! Every apply is a restart-class change for now: kanata's live reload, for a change that does not touch the device
//! options, is #21's.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::activate::{self, ACTIVE_FILE, Activated, Setup, port_in_use, wait_for_layer};
use crate::check::{self, CheckOutcome};
use crate::fsutil;
use crate::kanata::tcp::KanataLink;
use crate::kbd;
use crate::preset::Preset;
use crate::revert::{self, Class, RECORD_FILE, Record, UnitBackup, Waits};
use crate::service::{Service, Status, Systemd, UinputAccess, UnitSpec};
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
}

/// Why an apply failed.
#[derive(Debug)]
pub enum Error {
    /// An earlier change waits for Keep or Revert (ADR 0012, apply step 5); nothing was written.
    Pending,
    /// The start's own failures before the unit is touched: the config, the check, the port; active.kbd is unchanged.
    Activate(activate::Error),
    /// The record or the timer could not be made; active.kbd is as it was and kanata was not touched.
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
    let state_dir = &setup.state_dir;
    // held from the look at the record until the timer exists (revert::Lock): a second apply or a session that starts
    // meanwhile sees either no record or one with its timer
    let lock = revert::lock(state_dir)?;
    if revert::read(state_dir)?.is_some() {
        return Err(Error::Pending);
    }
    let config = kbd::generate(preset).map_err(activate::Error::from)?;
    let status = service.status().map_err(activate::Error::from)?;
    let running = matches!(
        status,
        Status::Running | Status::Starting | Status::Stopping
    );
    if !running && port_in_use(setup.port) {
        return Err(activate::Error::PortTaken(setup.port).into());
    }
    fsutil::ensure_private_dir(state_dir).map_err(activate::Error::Io)?;
    let target = state_dir.join(ACTIVE_FILE);
    let staged = fsutil::stage(&target, config.as_bytes()).map_err(activate::Error::Io)?;
    if let CheckOutcome::Invalid { diagnostics } =
        check::check_file(&setup.kanata, staged.path()).map_err(activate::Error::Io)?
    {
        return Err(activate::Error::Check { diagnostics }.into());
    }
    let unit_path = service.unit_path();
    let record = Record {
        active: target.clone(),
        previous_text: previous(&target)?,
        previous_preset: active.map(str::to_owned),
        was_active: running,
        class: Class::Restart,
        port: setup.port,
        unit: Some(UnitBackup {
            previous_text: previous(&unit_path)?,
            path: unit_path,
        }),
    };
    revert::write(state_dir, &record)?;
    if let Err(e) = staged.commit() {
        undo(state_dir, &record);
        return Err(activate::Error::Io(e).into());
    }
    let length = Class::Restart.timer_length(countdown.length);
    if let Err(e) = revert::schedule(systemd, &countdown.ctl, state_dir, length) {
        undo(state_dir, &record);
        return Err(e.into());
    }
    drop(lock);
    let spec = UnitSpec {
        binary: setup.kanata.clone(),
        config: target,
        port: setup.port,
    };
    let live = if running {
        service.restart(&spec, uinput)
    } else {
        service.start(&spec, uinput)
    }
    .map_err(activate::Error::from)
    .and_then(|()| {
        let link = connect(setup.port);
        wait_for_layer(service, &link, setup.wait).map(|answer| (answer, link))
    });
    match live {
        Ok(((version, layer), link)) => Ok((
            Activated {
                preset: name.to_owned(),
                version,
                layer,
            },
            link,
        )),
        Err(cause) => match revert::revert(state_dir, systemd, &connect, &Waits::default()) {
            Ok(_) => Err(Error::Reverted(cause)),
            Err(revert) => Err(Error::RevertFailed {
                cause: Box::new(cause),
                revert: Box::new(revert),
            }),
        },
    }
}

/// Puts active.kbd back and removes the record, for an apply that stopped before its timer existed.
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
