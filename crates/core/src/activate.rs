//! Activating a preset (#59): ADR 0003's apply order for a start or a restart of kanata.
//!
//! [`activate`] picks the preset to run (creating the default preset in an empty store, ADR 0004),
//! makes its text (generated for an app preset, as it is for a text preset), and writes it as a
//! candidate next to active.kbd. Only when `kanata --check` passes on that candidate, by path, does
//! it replace active.kbd. Then the unit is started, or restarted when it already runs, and only then
//! is the TCP link made, so what it reports comes from the kanata now running; the call waits until
//! that link reports kanata's current layer and hands the link back to keep following it.
//!
//! A start of an inactive unit first probes the port: anything that accepts a connection there is
//! not our kanata, so nothing is written or started (ADR 0003, "The port"). A unit that is running,
//! starting or stopping is restarted without the probe, since our own kanata may hold the port; a
//! foreign process that took it meanwhile (say while the unit waited in `auto-restart`) is caught
//! after the restart instead: it does not answer `Hello` as kanata, so the link reports it too old
//! and the unit is stopped, as is a kanata that is really too old.
//! Reloading instead of restarting, and the revert countdown, are later work.
//!
//! Each instance of the unit ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)) runs its own file,
//! `active@<instance>.kbd`, generated with the device options of the instance ([`kbd::Devices`]). Before a file replaces
//! its instance's, the device options of every instance's config are checked against each other, so that no keyboard is
//! read by two kanatas whatever the generator did.
//!
//! Paths, the binary and the port come in as values; nothing here reads the environment.

use std::fmt;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use crate::apply::defcfg;
use crate::check::{self, CheckOutcome};
use crate::fsutil;
use crate::instance::InstanceId;
use crate::kanata::tcp::{Event, KanataLink};
use crate::kbd::{self, Devices, GenerateError};
use crate::layout::LayoutId;
use crate::service::{Service, ServiceError, Status, Systemd, UinputAccess, UnitSpec};
use crate::store::{self, Loaded, Store};
use crate::text::{self, Message};

/// The file kanata ran before ADR 0029, in the state directory (ADR 0004): the migration copies it to the default
/// instance's.
pub const ACTIVE_FILE: &str = "active.kbd";

/// The file the default instance runs: [`active_file`] of [`InstanceId::Default`].
pub const DEFAULT_ACTIVE_FILE: &str = "active@default.kbd";

/// The file `instance` runs, in the state directory: `active@<instance>.kbd`.
#[must_use]
pub fn active_file(instance: InstanceId) -> String {
    format!("active@{instance}.kbd")
}

/// How many journal lines a failure carries.
pub(crate) const JOURNAL_LINES: usize = 10;

/// How long the port probe waits for a connection.
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);

/// What an activation needs besides the store, the unit and the link.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The kanata binary, from `kanata::locate`.
    pub kanata: PathBuf,
    /// `$XDG_STATE_HOME/kanata-gui`, which holds each instance's active file.
    pub state_dir: PathBuf,
    /// The instance that runs it; its unit is the [`Service`]'s.
    pub instance: InstanceId,
    /// The keyboards the instance reads, which its config's `defcfg` names.
    pub devices: Devices,
    /// The TCP port the instance listens on, on 127.0.0.1.
    pub port: u16,
    /// The layout of the default preset, if the store is empty.
    pub layout: LayoutId,
    /// How long to wait, after the unit started, for kanata to report its layer.
    pub wait: Duration,
}

/// kanata runs the preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activated {
    /// The preset's name.
    pub preset: String,
    /// The version kanata reported.
    pub version: String,
    /// The layer kanata reported.
    pub layer: String,
}

/// Why an activation failed.
#[derive(Debug)]
pub enum Error {
    /// Reading the store, or creating the default preset, failed.
    Store(store::Error),
    /// The store holds presets, but none the app can read.
    NoPreset,
    /// An app preset could not be turned into a config.
    Generate(GenerateError),
    /// Writing active.kbd, or running `kanata --check`, failed.
    Io(io::Error),
    /// `kanata --check` refused the config; active.kbd is unchanged and nothing was started.
    Check {
        /// kanata's output, as it printed it.
        diagnostics: String,
    },
    /// Something other than our kanata listens on the port; nothing was written or started.
    PortTaken(u16),
    /// Writing, starting or restarting the unit failed.
    Service(ServiceError),
    /// What answers on the port is not a kanata the app supports; the unit was stopped.
    TooOld {
        /// What `HelloOk` reported, if anything.
        version: Option<String>,
    },
    /// kanata kept its old config: it refused the reload, or did not say whether it applied it (ADR 0003).
    ReloadRefused {
        /// kanata's own message, or what is known.
        detail: String,
    },
    /// A text preset was to run while a keyboard is claimed: the app cannot write the device options into its `defcfg`
    /// (ADR 0029). Nothing was written.
    TextWhileClaimed,
    /// The configs of two instances would read this keyboard; nothing was written.
    DeviceClash { name: String },
    /// The unit was started but kanata did not report a layer in time.
    NoAnswer {
        /// The unit's state at that point.
        status: Status,
        /// The last journal lines.
        journal: Vec<String>,
    },
}

impl Error {
    /// What the user reads (ADR 0011); a variant that wraps another error carries its text as the detail.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Store(e) => Message::StoreFailed {
                detail: e.to_string(),
            },
            Self::NoPreset => Message::NoPreset,
            Self::Generate(GenerateError::InvalidTimeout { .. }) => Message::HoldTimeoutZero,
            Self::Generate(GenerateError::InvalidMacro { .. }) => {
                crate::key_edit::Panel::macro_limits()
            }
            Self::Generate(GenerateError::InvalidOneShotTimeout { .. }) => {
                Message::OneShotTimeoutZero
            }
            Self::Generate(GenerateError::InvalidTapDance { .. }) => {
                crate::key_edit::Panel::tap_dance_limits()
            }
            Self::Generate(GenerateError::InvalidCapsWordTimeout { .. }) => {
                Message::CapsWordTimeoutZero
            }
            Self::Generate(GenerateError::InvalidUnicode { .. }) => Message::UnicodeInvalid,
            Self::Generate(GenerateError::InvalidMouse { .. }) => Message::MouseTimingInvalid,
            Self::Generate(GenerateError::InvalidChord { chord }) => Message::ChordInvalid {
                number: u32::try_from(*chord).map_or(u32::MAX, |at| at.saturating_add(1)),
            },
            Self::Generate(GenerateError::InvalidSequence { sequence }) => {
                Message::SequenceInvalid {
                    number: u32::try_from(*sequence).map_or(u32::MAX, |at| at.saturating_add(1)),
                }
            }
            Self::Generate(e) => Message::GenerateFailed {
                detail: e.to_string(),
            },
            Self::Io(e) => Message::IoFailed {
                detail: e.to_string(),
            },
            Self::Check { diagnostics } => Message::CheckRefused {
                diagnostics: diagnostics.clone(),
            },
            Self::PortTaken(port) => Message::PortTaken { port: *port },
            Self::Service(e) => e.message(),
            Self::TooOld { version: Some(v) } => Message::TooOld { version: v.clone() },
            Self::TooOld { version: None } => Message::TooOldUnknown,
            Self::ReloadRefused { detail } => Message::ReloadRefused {
                detail: detail.clone(),
            },
            Self::TextWhileClaimed => Message::TextPresetClaimed,
            Self::DeviceClash { name } => Message::DeviceClash { name: name.clone() },
            Self::NoAnswer { status, .. } => Message::NoAnswer {
                status: format!("{status:?}"),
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

impl From<store::Error> for Error {
    fn from(e: store::Error) -> Self {
        Self::Store(e)
    }
}

impl From<GenerateError> for Error {
    fn from(e: GenerateError) -> Self {
        Self::Generate(e)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<ServiceError> for Error {
    fn from(e: ServiceError) -> Self {
        Self::Service(e)
    }
}

/// Runs the preset `wanted` names (the setting; see [`Store::resolve_active`] for the fallback) and
/// waits until kanata reports its layer. `connect` makes the app's link to `127.0.0.1:<port>`; it
/// is called once the unit is up, and the link is returned with the result. Drop the app's previous
/// link before calling, as a restart ends its connection anyway. Blocks for up to `setup.wait` plus
/// the time systemd takes: call it off the UI thread.
///
/// # Errors
/// See [`Error`]. active.kbd is unchanged after an error up to and including the check. From then
/// on it holds the new, checked config even when the unit then fails to start or kanata does not
/// answer; putting the previous one back is the revert countdown's job (ADR 0003).
pub fn activate<S: Systemd, L: KanataLink>(
    store: &Store,
    service: &Service<S>,
    connect: impl FnOnce() -> L,
    setup: &Setup,
    wanted: Option<&str>,
    uinput: &UinputAccess,
) -> Result<(Activated, L), Error> {
    let (preset, text) = preset_text(store, setup, wanted)?;
    let running = matches!(
        service.status()?,
        Status::Running | Status::Starting | Status::Stopping
    );
    if !running && port_in_use(setup.port) {
        return Err(Error::PortTaken(setup.port));
    }
    write_active(&setup.kanata, &setup.state_dir, setup.instance, &text)?;
    let spec = unit_spec(setup);
    if running {
        service.restart(&spec, uinput)?;
    } else {
        service.start(&spec, uinput)?;
    }
    let link = connect();
    let (version, layer) = wait_for_layer(service, &link, setup.wait)?;
    Ok((
        Activated {
            preset,
            version,
            layer,
        },
        link,
    ))
}

/// What the unit of `setup`'s instance runs.
#[must_use]
pub fn unit_spec(setup: &Setup) -> UnitSpec {
    UnitSpec {
        binary: setup.kanata.clone(),
        state_dir: setup.state_dir.clone(),
        port: setup.port,
    }
}

/// The text of a stored preset for an instance that reads `devices`: an app preset generated with them, a text preset as
/// it is, which only an instance alone may run (ADR 0029).
///
/// # Errors
/// [`Error::Generate`], or [`Error::TextWhileClaimed`].
pub fn loaded_text(loaded: &Loaded, devices: &Devices) -> Result<String, Error> {
    match loaded {
        Loaded::App(p) => Ok(kbd::generate_for(p, devices)?),
        Loaded::Text(_) if devices.claims() => Err(Error::TextWhileClaimed),
        Loaded::Text(t) => Ok(t.clone()),
    }
}

/// The preset `wanted` names (see [`Store::resolve_active`]; a store with none gets the default one on `setup.layout`) and
/// the config text it makes for `setup`'s instance.
fn preset_text(
    store: &Store,
    setup: &Setup,
    wanted: Option<&str>,
) -> Result<(String, String), Error> {
    store.ensure_default(setup.layout)?;
    let preset = store.resolve_active(wanted)?.ok_or(Error::NoPreset)?;
    let text = loaded_text(&store.load(&preset)?, &setup.devices)?;
    Ok((preset, text))
}

/// Writes the config of the preset `wanted` names as the instance's active file, as a start does, and starts nothing: what
/// the unit needs to be enabled for the next login before kanata ran from the app. Returns the file's path.
///
/// # Errors
/// See [`Error`]; the file is unchanged after an error.
pub fn prepare(store: &Store, setup: &Setup, wanted: Option<&str>) -> Result<PathBuf, Error> {
    let (_, text) = preset_text(store, setup, wanted)?;
    write_active(&setup.kanata, &setup.state_dir, setup.instance, &text)
}

/// Checks the config of the preset `wanted` names for `setup`'s instance with `kanata --check`, in the state directory, and
/// writes nothing: a claim checks both configs it changes before it writes either (ADR 0029).
///
/// # Errors
/// See [`Error`].
pub fn verify(store: &Store, setup: &Setup, wanted: Option<&str>) -> Result<(), Error> {
    let (_, text) = preset_text(store, setup, wanted)?;
    fsutil::ensure_private_dir(&setup.state_dir)?;
    let target = setup.state_dir.join(active_file(setup.instance));
    // dropped without a commit: the candidate goes and the active file stays
    let staged = fsutil::stage(&target, text.as_bytes())?;
    match check::check_file(&setup.kanata, staged.path())? {
        CheckOutcome::Valid { .. } => Ok(()),
        CheckOutcome::Invalid { diagnostics } => Err(Error::Check { diagnostics }),
    }
}

/// The instances whose active file is in `state_dir`, by its name.
fn instances_in(state_dir: &Path) -> io::Result<Vec<InstanceId>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(state_dir)?.flatten() {
        let name = entry.file_name();
        if let Some(instance) = name
            .to_str()
            .and_then(|n| n.strip_prefix("active@"))
            .and_then(|n| n.strip_suffix(".kbd"))
            .and_then(InstanceId::parse)
        {
            found.push(instance);
        }
    }
    Ok(found)
}

/// Whether `text`, as `instance`'s config, and the active files of the other instances in `state_dir` read every keyboard
/// once at most (`defcfg::device_clash`).
///
/// # Errors
/// [`Error::DeviceClash`] with the keyboard, or [`Error::Io`] when a file cannot be read.
pub fn check_devices(state_dir: &Path, instance: InstanceId, text: &str) -> Result<(), Error> {
    let mut configs = vec![text.to_owned()];
    for other in instances_in(state_dir)? {
        if other == instance {
            continue;
        }
        match std::fs::read_to_string(state_dir.join(active_file(other))) {
            Ok(config) => configs.push(config),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    match defcfg::device_clash(configs.iter().map(String::as_str)) {
        Some(name) => Err(Error::DeviceClash { name }),
        None => Ok(()),
    }
}

/// Writes `text` as `instance`'s active file in `state_dir` if `kanata --check` passes on it in that directory and no
/// keyboard would be read by two instances ([`check_devices`]), and returns the file's path. The directory is created with
/// mode 0700, the file has 0600, and temp files a crashed earlier write left there are removed first.
///
/// # Errors
/// [`Error::Check`] with kanata's output, [`Error::DeviceClash`], or [`Error::Io`]; either way the file is unchanged.
pub fn write_active(
    kanata: &Path,
    state_dir: &Path,
    instance: InstanceId,
    text: &str,
) -> Result<PathBuf, Error> {
    fsutil::ensure_private_dir(state_dir)?;
    // why: leftovers only waste space; failing to remove one must not block an apply
    let _ = fsutil::remove_stale_tmp(state_dir, Path::new("/proc"), fsutil::STALE_AGE);
    let target = state_dir.join(active_file(instance));
    let staged = fsutil::stage(&target, text.as_bytes())?;
    match check::check_file(kanata, staged.path())? {
        CheckOutcome::Valid { .. } => {
            check_devices(state_dir, instance, text)?;
            staged.commit()?;
            Ok(target)
        }
        CheckOutcome::Invalid { diagnostics } => Err(Error::Check { diagnostics }),
    }
}

/// Whether anything accepts a connection on `127.0.0.1:<port>`.
#[must_use]
pub fn port_in_use(port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), PROBE_TIMEOUT).is_ok()
}

/// Waits for a `Connected` and then a layer; returns the version and the layer.
pub(crate) fn wait_for_layer<S: Systemd>(
    service: &Service<S>,
    link: &dyn KanataLink,
    wait: Duration,
) -> Result<(String, String), Error> {
    let deadline = Instant::now() + wait;
    let mut version = None;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match link.events().recv_timeout(left) {
            Ok(Event::Connected { version: v, .. }) => version = Some(v),
            Ok(Event::LayerChange { name } | Event::CurrentLayerName { name }) => {
                if let Some(v) = version {
                    return Ok((v, name));
                }
            }
            Ok(Event::Disconnected) => version = None,
            Ok(Event::TooOld { version }) => {
                // why: the stop is best effort; the version problem is what the user must see
                let _ = service.stop();
                return Err(Error::TooOld { version });
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    Err(Error::NoAnswer {
        status: service.status()?,
        journal: service.journal_or_reason(JOURNAL_LINES),
    })
}

#[cfg(test)]
mod tests;
