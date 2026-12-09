//! What the session tells the frontend.

use std::sync::Arc;

use kanata_gui_core::activate::{self, Activated};
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::service::{ServiceError, Status, SystemdError};
use kanata_gui_core::settings::{Problem, Settings};

/// kanata's unit, as the last poll found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Not polled yet.
    Unknown,
    /// systemd could not be asked.
    Unreachable(SystemdError),
    /// There is no unit file loaded: kanata was never started from the app.
    NotInstalled,
    /// The unit file is loaded but systemd cannot use it, or it is masked.
    Broken {
        load_state: String,
    },
    /// Starting, or waiting to be restarted after a failure.
    Starting,
    Running,
    Stopping,
    /// Not running, and not failed: never started, stopped, or ended by the emergency exit.
    Stopped,
    /// The unit failed.
    Failed {
        /// Why, from systemd's `Result`. A sentence until the text moves to the catalog (#18).
        reason: String,
        /// systemd stopped retrying.
        start_limit_hit: bool,
        /// The last journal lines, read when the unit failed.
        journal: Vec<String>,
    },
}

impl Unit {
    pub(crate) fn from_status(status: Status, journal: Vec<String>) -> Self {
        match status {
            Status::NotInstalled => Self::NotInstalled,
            Status::Broken { load_state } => Self::Broken { load_state },
            Status::Starting => Self::Starting,
            Status::Running => Self::Running,
            Status::Stopping => Self::Stopping,
            Status::Stopped => Self::Stopped,
            Status::Failed {
                reason,
                start_limit_hit,
            } => Self::Failed {
                reason,
                start_limit_hit,
                journal,
            },
        }
    }

    /// kanata runs or is about to: a link to it is worth making, and quitting leaves it running.
    #[must_use]
    pub const fn is_up(&self) -> bool {
        matches!(self, Self::Running | Self::Starting)
    }
}

/// The app's TCP link to kanata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// No link: kanata does not run, or a start or stop is under way.
    Off,
    /// Trying to reach kanata.
    Connecting,
    /// kanata answered and its version is supported.
    Connected { version: String },
    /// The connection was lost; the link is trying again.
    Lost,
    /// What answers on the port is not a kanata the app supports: an older kanata, or another program.
    Foreign {
        /// The version it reported, if it reported one.
        version: Option<String>,
    },
}

/// kanata's state: the unit and the link as one, so a frontend never combines them itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanataState {
    pub unit: Unit,
    pub link: Link,
    /// The active layer, while connected.
    pub layer: Option<String>,
    /// A start or a stop runs: the frontend offers neither until it ends.
    pub busy: bool,
}

/// What the frontend offers for kanata now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub start: bool,
    /// A start restarts kanata, which runs or is about to: the frontend calls it Restart.
    pub restarts: bool,
    pub stop: bool,
}

impl KanataState {
    /// What a frontend offers in this state.
    #[must_use]
    pub const fn offer(&self) -> Offer {
        let idle = !self.busy;
        let up = matches!(self.unit, Unit::Running | Unit::Starting | Unit::Stopping);
        Offer {
            start: idle,
            restarts: up,
            stop: idle && up,
        }
    }

    /// Whether quitting now may leave kanata running: it is up, a start or stop runs, or its state is not known.
    #[must_use]
    pub const fn quit_leaves_kanata(&self) -> bool {
        self.busy
            || matches!(
                self.unit,
                Unit::Running
                    | Unit::Starting
                    | Unit::Stopping
                    | Unit::Unknown
                    | Unit::Unreachable(_)
            )
    }
}

impl Default for KanataState {
    fn default() -> Self {
        Self {
            unit: Unit::Unknown,
            link: Link::Off,
            layer: None,
            busy: false,
        }
    }
}

/// Why a start failed.
#[derive(Clone, Debug)]
pub enum StartError {
    /// No usable kanata binary: what the search found instead.
    NoKanata(Located),
    /// The activation failed; see [`activate::Error`] for what was left as it was.
    Activate(Arc<activate::Error>),
    /// The start's thread ended without an answer.
    Interrupted,
}

impl std::fmt::Display for StartError {
    // why: the sentences move to the catalog with #18; until then the frontends show these
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoKanata(Located::NotFound { .. }) => {
                f.write_str("kanata was not found on PATH or in ~/.cargo/bin")
            }
            Self::NoKanata(Located::Found { path, .. }) => write!(
                f,
                "{} was built without its TCP server, which the app needs",
                path.display()
            ),
            Self::NoKanata(Located::TooOld {
                path,
                version,
                minimum,
            }) => write!(
                f,
                "{} is kanata {version}; the app needs {minimum} or newer",
                path.display()
            ),
            Self::NoKanata(Located::Broken { path, reason }) => {
                write!(f, "{} does not run: {reason}", path.display())
            }
            Self::Activate(e) => e.fmt(f),
            Self::Interrupted => {
                f.write_str("the start ended without an answer; look at kanata's state")
            }
        }
    }
}

/// Why a stop failed.
#[derive(Clone, Debug)]
pub enum StopError {
    Service(Arc<ServiceError>),
    /// The stop's thread ended without an answer.
    Interrupted,
}

impl std::fmt::Display for StopError {
    // why: as for StartError
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Service(e) => e.fmt(f),
            Self::Interrupted => {
                f.write_str("the stop ended without an answer; look at kanata's state")
            }
        }
    }
}

/// What the frontend is told to do with its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Show,
    /// Ask before quitting, saying why.
    ConfirmQuit(QuitNote),
    /// Quit the app with `code`.
    Quit {
        code: i32,
    },
}

/// What the Quit question tells the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitNote {
    /// kanata is a user unit: it keeps remapping the keyboard after the app quits.
    KanataKeepsRunning,
    /// A start or stop runs, or kanata's state is not known: it may keep running after the app quits.
    KanataMayKeepRunning,
}

/// What the session tells the frontend.
#[derive(Clone, Debug)]
pub enum Event {
    /// kanata's state, whenever any of it changes.
    Kanata(KanataState),
    /// A start ended: kanata runs the preset, or why not.
    Started(Result<Activated, StartError>),
    /// A stop ended.
    Stopped(Result<(), StopError>),
    Window(Order),
    /// The settings: once at start-up, after kanata's state, and after each change.
    Settings(Settings),
    /// A settings or state file cannot be trusted, or could not be written; the file's path is in the problem. Sent
    /// at start-up for a file that cannot be trusted, and after a change or a start whose write failed.
    SettingsProblem(Problem),
}
