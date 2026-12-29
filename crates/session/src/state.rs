//! What the session tells the frontend.

use std::sync::Arc;

use std::path::PathBuf;

use kanata_gui_core::activate::{self, Activated};
use kanata_gui_core::apply;
use kanata_gui_core::first_run::{KanataCheck, LayoutCheck, Others};
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::locate::{BundledProblem, Located};
use kanata_gui_core::keyboard::KeyboardView;
use kanata_gui_core::presets::{List as PresetList, Refusal as PresetRefusal};
use kanata_gui_core::sandbox::UinputSetup;
use kanata_gui_core::service::{FailReason, ServiceError, Status, SystemdError, UinputAccess};
use kanata_gui_core::settings::{Problem, Settings, WindowState};
use kanata_gui_core::setup::{Outcome, Verb};
use kanata_gui_core::text::{self, Message};
use kanata_gui_core::text_preset::Danger;

use crate::autostart::AutostartState;
use crate::shortcuts::ShortcutsState;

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
        /// Why, from systemd's `Result`.
        reason: FailReason,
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

    /// What the user reads of the unit's state.
    #[must_use]
    pub const fn message(&self) -> Message {
        match self {
            Self::Unknown => Message::UnitUnknown,
            Self::Unreachable(_) => Message::UnitUnreachable,
            Self::NotInstalled => Message::UnitNotInstalled,
            Self::Broken { .. } => Message::UnitBroken,
            Self::Starting => Message::UnitStarting,
            Self::Running => Message::UnitRunning,
            Self::Stopping => Message::UnitStopping,
            Self::Stopped => Message::UnitStopped,
            Self::Failed { .. } => Message::UnitFailed,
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

impl Link {
    /// What the user reads of the link.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Off => Message::LinkOff,
            Self::Connecting => Message::LinkConnecting,
            Self::Connected { version } => Message::LinkConnected {
                version: version.clone(),
            },
            Self::Lost => Message::LinkLost,
            Self::Foreign {
                version: Some(version),
            } => Message::LinkTooOld {
                version: version.clone(),
            },
            Self::Foreign { version: None } => Message::LinkForeign,
        }
    }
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
    /// The instance the unit, the link and the layer are of: the one the window shows (ADR 0029).
    pub shown: InstanceId,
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

/// What the frontend says of kanata's state, finished by its messages, so every frontend says the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanataWords {
    pub unit: Message,
    pub link: Message,
    /// Why the unit failed or cannot be reached, when it did.
    pub failure: Option<Message>,
    /// The heading over the journal's lines.
    pub journal_title: Message,
    /// The last journal lines, read when the unit failed: what the system wrote, shown as it is.
    pub journal: Vec<String>,
    /// The active layer's name, or the words for there being none.
    pub layer: Message,
}

impl KanataState {
    /// The words for this state.
    #[must_use]
    pub fn words(&self) -> KanataWords {
        let (failure, journal) = match &self.unit {
            Unit::Failed {
                reason, journal, ..
            } => (Some(reason.message()), journal.clone()),
            Unit::Unreachable(e) => (
                Some(Message::SystemdUnreachable {
                    detail: e.to_string(),
                }),
                Vec::new(),
            ),
            _ => (None, Vec::new()),
        };
        KanataWords {
            unit: self.unit.message(),
            link: self.link.message(),
            failure,
            journal_title: Message::JournalTitle {
                count: u32::try_from(journal.len()).unwrap_or(u32::MAX),
            },
            journal,
            layer: self
                .layer
                .clone()
                .map_or(Message::NoLayer, |name| Message::LayerName { name }),
        }
    }
}

impl Default for KanataState {
    fn default() -> Self {
        Self {
            unit: Unit::Unknown,
            link: Link::Off,
            layer: None,
            busy: false,
            shown: InstanceId::Default,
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

impl StartError {
    /// What the user reads.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::NoKanata(Located::NotFound { .. }) => Message::KanataNotFound,
            Self::NoKanata(Located::Found { path, .. }) => Message::KanataNoTcpServer {
                path: path.display().to_string(),
            },
            Self::NoKanata(Located::TooOld {
                path,
                version,
                minimum,
            }) => Message::KanataTooOld {
                path: path.display().to_string(),
                version: version.to_string(),
                minimum: minimum.to_string(),
            },
            Self::NoKanata(Located::Broken { path, reason }) => Message::KanataBroken {
                path: path.display().to_string(),
                reason: reason.clone(),
            },
            Self::NoKanata(Located::BrokenInstall(problem)) => bundled_message(problem),
            Self::Activate(e) => e.message(),
            Self::Interrupted => Message::StartInterrupted,
        }
    }
}

// why: for a log; what the user reads is `StartError::message`
impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&text::english(&self.message()))
    }
}

/// Why a stop failed.
#[derive(Clone, Debug)]
pub enum StopError {
    Service(Arc<ServiceError>),
    /// The stop's thread ended without an answer.
    Interrupted,
}

impl StopError {
    /// What the user reads.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Service(e) => e.message(),
            Self::Interrupted => Message::StopInterrupted,
        }
    }
}

// why: as for StartError
impl std::fmt::Display for StopError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&text::english(&self.message()))
    }
}

/// The keyboard access ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)): whether this login session can use the
/// keyboards for kanata, and how the access is set up from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    pub uinput: UinputAccess,
    /// The helper through pkexec, or in a Flatpak the commands the user runs on the host.
    pub setup: UinputSetup,
    /// A run of the helper is under way: the frontend offers neither setting up nor removing until it ends.
    pub busy: bool,
}

impl Access {
    /// What the user reads of it: nothing once this session has the access; otherwise what setting it up does (said
    /// plainly, before the user asks), that a new login is what is missing, or in a Flatpak the host's commands.
    #[must_use]
    pub fn message(&self) -> Option<Message> {
        match (&self.uinput, &self.setup) {
            (UinputAccess::Ready, _) => None,
            (UinputAccess::NeedsRelogin { .. }, _) => Some(Message::AccessNeedsRelogin),
            (UinputAccess::NotMember, UinputSetup::Polkit) => Some(Message::AccessNeeded),
            (UinputAccess::NotMember, setup @ UinputSetup::HostCommands(_)) => setup.message(),
        }
    }

    /// Whether the frontend offers to set the access up now: the account is not in the groups, polkit can be asked,
    /// and no run is under way.
    #[must_use]
    pub const fn offers_setup(&self) -> bool {
        !self.busy
            && matches!(self.uinput, UinputAccess::NotMember)
            && matches!(self.setup, UinputSetup::Polkit)
    }
}

/// What happened to the user's presets and settings when the setup was undone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    /// They stay, as the user chose.
    Kept,
    Deleted,
    /// They could not all be deleted; the system's reason.
    Failed(String),
}

/// How undoing the setup ended, step by step ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)): every step runs
/// whatever the one before it did, and each says how it ended.
#[derive(Clone, Debug)]
pub struct Undone {
    /// Our unit stopped, disabled and deleted.
    pub unit: Result<(), Arc<ServiceError>>,
    pub data: Data,
    /// The helper's run that took the user out of the groups, or in a Flatpak the commands for the host.
    pub access: Outcome,
}

impl Undone {
    /// Whether every step did what it was asked: the commands of a Flatpak are for the user to run, so they count.
    #[must_use]
    pub fn worked(&self) -> bool {
        self.unit.is_ok()
            && !matches!(self.data, Data::Failed(_))
            && matches!(
                self.access,
                Outcome::Done(Verb::Remove) | Outcome::OnHostRemoval(_)
            )
    }

    /// What the user reads, a line for each step.
    #[must_use]
    pub fn messages(&self) -> Vec<Message> {
        vec![
            self.unit
                .as_ref()
                .map_or_else(|e| e.message(), |()| Message::UndoUnitRemoved),
            match &self.data {
                Data::Kept => Message::UndoDataKept,
                Data::Deleted => Message::UndoDataDeleted,
                Data::Failed(detail) => Message::UndoDataFailed {
                    detail: detail.clone(),
                },
            },
            self.access.message(),
        ]
    }
}

/// An imported keyboard geometry in the library (#46).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomLayout {
    /// What the layout is stored and picked by.
    pub id: String,
    /// What the picker shows.
    pub name: String,
}

/// One key of an imported file, for the step that assigns its code (#46).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeometryRow {
    /// Where the key is in the file and what it says: `#7 "Q"`.
    pub label: String,
    /// The code the legend suggests, if it names the key.
    pub suggested: Option<u16>,
}

/// An imported file waiting for its keys' codes (#46): see [`crate::Session::import_geometry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeometryDraft {
    /// The name the file gives the board.
    pub name: String,
    pub keys: Vec<GeometryRow>,
}

/// The first-run checks (#15): what kanata needs before it can remap the keyboard, each a typed value the page draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checks {
    /// The kanata binary a start would run.
    pub kanata: KanataCheck,
    pub access: Access,
    /// Every other kanata that would fight the app's for the keyboard.
    pub others: Others,
    /// Why the last stop of another kanata's unit failed, until the next one.
    pub stop_failed: Option<Message>,
    pub layout: LayoutCheck,
    /// The imported keyboard geometries (#46), by name, which the picker lists after the built-in layouts.
    pub custom_layouts: Vec<CustomLayout>,
    /// The id of the imported geometry in use, in place of `layout`'s.
    pub custom_chosen: Option<String>,
    /// A config of kanata's own, which the page notices.
    pub config: Option<PathBuf>,
    /// The checks run again: the values are the last run's until it ends.
    pub busy: bool,
}

impl Checks {
    /// Whether every required check passes, so the main page need not wait: a usable kanata, the keyboard access in this
    /// session, no other kanata that surely runs and a picked layout. kanata's own config is only noticed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.kanata.passed()
            && self.access.uinput == UinputAccess::Ready
            && self.others.passed()
            && self.layout.passed()
    }

    /// What the user reads of the kanata a start would run: that it is ready, or why not, as a start would say.
    #[must_use]
    pub fn kanata_message(&self) -> Message {
        match &self.kanata {
            KanataCheck::Ready { version } => Message::CheckKanataReady {
                version: version.clone(),
            },
            KanataCheck::Unusable { located, .. } => {
                StartError::NoKanata(located.clone()).message()
            }
        }
    }

    /// What the user reads of the keyboard access: as [`Access::message`], and that it is ready once it is.
    #[must_use]
    pub fn access_message(&self) -> Message {
        self.access.message().unwrap_or(Message::CheckAccessReady)
    }

    /// What the user reads of the other kanata, when there is none.
    #[must_use]
    pub fn others_message(&self) -> Option<Message> {
        match (self.others.found.is_empty(), self.others.partial) {
            (false, _) => None,
            (true, false) => Some(Message::CheckNoOthers),
            (true, true) => Some(Message::CheckOthersPartial),
        }
    }

    /// What the user reads of kanata's own config.
    #[must_use]
    pub fn config_message(&self) -> Option<Message> {
        self.config.as_ref().map(|path| Message::CheckKanataConfig {
            path: path.display().to_string(),
        })
    }
}

/// What the frontend is told to do with its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Give the window this size and maximized state before it shows; sent once at start-up, before the first
    /// [`Order::Show`], when the frontend keeps a window ([`crate::Dirs::window`]). A size of `None` is the frontend's own.
    Restore(WindowState),
    Show,
    /// Closing the window keeps the app in the tray: hide it; the tray's Open or a second launch raises it again (#26).
    Hide,
    /// A second launch asked for this window: bring it up, with the activation token of the launch when it had one, so a
    /// Wayland compositor lets it take the focus ([ADR 0009](../../../docs/adr/0009-frontend-identity.md)).
    Raise(Option<String>),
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
    /// The preset has changes that are not applied: they are lost.
    UnappliedChanges,
}

impl QuitNote {
    /// What the Quit question says.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::KanataKeepsRunning => Message::QuitKeepsRunning,
            Self::KanataMayKeepRunning => Message::QuitMayKeepRunning,
            Self::UnappliedChanges => Message::QuitUnapplied,
        }
    }
}

/// Why the bundled kanata cannot be used.
fn bundled_message(problem: &BundledProblem) -> Message {
    match problem {
        BundledProblem::Missing { path } => Message::BundledMissing {
            path: path.display().to_string(),
        },
        BundledProblem::TooOld {
            path,
            version,
            minimum,
        } => Message::BundledTooOld {
            path: path.display().to_string(),
            version: version.to_string(),
            minimum: minimum.to_string(),
        },
        BundledProblem::Broken { path, reason } => Message::BundledBroken {
            path: path.display().to_string(),
            reason: reason.clone(),
        },
    }
}

/// How much a notice matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Something works, but not as the user installed it.
    Warning,
    /// Something cannot work.
    Error,
}

/// What the session tells of the kanata program the app found, when it is not the bundled one in good order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub severity: Severity,
    /// What is the matter and what to do about it.
    pub message: Message,
    /// Why, in the words of the problem.
    pub detail: Message,
}

impl Notice {
    /// What the user is told of what the search for kanata found; `None` when nothing is the matter, or when it is
    /// something a start reports by itself (no kanata at all, one too old, one that does not run).
    #[must_use]
    pub fn of(found: &Located) -> Option<Self> {
        match found {
            Located::BrokenInstall(problem) => Some(Self {
                severity: Severity::Error,
                message: Message::InstallBroken,
                detail: bundled_message(problem),
            }),
            Located::Found {
                path,
                bundled_problem: Some(problem),
                ..
            } => Some(Self {
                severity: Severity::Warning,
                message: Message::KanataInstead {
                    path: path.display().to_string(),
                },
                detail: bundled_message(problem),
            }),
            _ => None,
        }
    }
}

/// The active preset's changes and the countdown of an applied one (#65, [ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The active preset is an app preset, whose keys the user can change.
    pub editable: bool,
    /// The preset has changes kanata does not run.
    pub unapplied: bool,
    /// While an applied change waits for Keep or Revert: the whole seconds before it is reverted, read from the timer.
    pub revert_in: Option<u32>,
    /// An apply, Keep or Revert is under way.
    pub busy: bool,
}

impl Changes {
    /// What the page says of them: the question while a change waits, the unapplied changes otherwise.
    #[must_use]
    pub const fn message(&self) -> Option<Message> {
        match self.revert_in {
            Some(count) => Some(Message::KeepQuestion { count }),
            None if self.unapplied => Some(Message::ChangesUnapplied),
            None => None,
        }
    }

    /// Whether Apply and Discard are offered.
    #[must_use]
    pub const fn offers_apply(&self) -> bool {
        self.unapplied && self.revert_in.is_none() && !self.busy
    }

    /// Whether Keep and Revert are offered.
    #[must_use]
    pub const fn offers_keep(&self) -> bool {
        self.revert_in.is_some() && !self.busy
    }

    /// Whether leaving the preset loses changes, so the session asks first: there are changes that are not applied and
    /// none runs on trial. The Quit question and the question before another preset is shown ask by this rule.
    #[must_use]
    pub const fn asks_before_leaving(&self) -> bool {
        self.unapplied && self.revert_in.is_none()
    }
}

/// The question before another preset is shown while the shown one has changes that are not applied (#23).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectNote {
    /// The preset the user picked.
    pub name: String,
}

/// The name an imported file would take is another preset's (#30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportClash {
    /// The file.
    pub path: PathBuf,
    /// The name that is taken.
    pub name: String,
    /// The first free name from it, to offer.
    pub suggested: String,
}

impl ImportClash {
    /// What the question says.
    #[must_use]
    pub fn message(&self) -> Message {
        Message::ImportClashQuestion {
            name: self.name.clone(),
        }
    }
}

/// A text preset cannot become an app preset (#47): what blocks it, one message for each construct, in kanata's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertRefused {
    /// The text preset.
    pub name: String,
    /// The reasons, in the order the text has them; never empty.
    pub reasons: Vec<Message>,
}

impl ConvertRefused {
    /// What the list of reasons is under.
    #[must_use]
    pub fn message(&self) -> Message {
        Message::ConvertRefusedIntro {
            name: self.name.clone(),
        }
    }
}

/// The source of the layer kanata is on, from its own config (#29): what the keyboard page shows of a text preset, as text and
/// not drawn on keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerText {
    /// The layer's name, as the config names it.
    pub layer: String,
    /// The `deflayer` text, as kanata read it.
    pub text: String,
}

impl LayerText {
    /// The heading over the text.
    #[must_use]
    pub fn message(&self) -> Message {
        Message::LayerTextTitle {
            name: self.layer.clone(),
        }
    }
}

/// The text of a text preset, opened in the editor (#29).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextOpened {
    pub name: String,
    pub text: String,
}

/// What `kanata --check` said of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// kanata accepts the text.
    Valid,
    /// kanata refuses it; its diagnostics, as it printed them.
    Invalid { diagnostics: String },
    /// kanata could not be asked, and why.
    Unchecked(Message),
}

/// The check of a text (#29), with what the text uses that needs a kanata built with `cmd`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChecked {
    /// The preset the text is for.
    pub name: String,
    pub verdict: Verdict,
    pub dangers: Vec<Danger>,
}

impl TextChecked {
    /// What the check says in a line.
    #[must_use]
    pub fn message(&self) -> Message {
        match &self.verdict {
            Verdict::Valid => Message::TextValid,
            Verdict::Invalid { .. } => Message::TextInvalid,
            Verdict::Unchecked(message) => message.clone(),
        }
    }

    /// kanata's diagnostics, when it refused the text; empty otherwise.
    #[must_use]
    pub fn diagnostics(&self) -> &str {
        match &self.verdict {
            Verdict::Invalid { diagnostics } => diagnostics,
            Verdict::Valid | Verdict::Unchecked(_) => "",
        }
    }

    /// The flag for the words that need `cmd`, with the reason; none when the text uses none.
    #[must_use]
    pub fn danger_message(&self) -> Option<Message> {
        danger_message(&self.dangers)
    }
}

/// A text that uses what needs a kanata built with `cmd` is about to run on a kanata that may have it (#29): ask first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DangerAsk {
    /// The text preset.
    pub name: String,
    /// The draft of the active preset to run, or none for the stored preset a switch runs.
    pub draft: Option<String>,
    pub dangers: Vec<Danger>,
}

impl DangerAsk {
    /// What the question says.
    #[must_use]
    pub fn message(&self) -> Message {
        Message::TextDangerQuestion {
            name: self.name.clone(),
            words: self
                .dangers
                .iter()
                .copied()
                .map(Danger::word)
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// A text preset about to run uses what needs a kanata built with `cmd` (#29): the flag before it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextWarned {
    pub name: String,
    pub dangers: Vec<Danger>,
}

impl TextWarned {
    /// What the flag says.
    #[must_use]
    pub fn message(&self) -> Option<Message> {
        danger_message(&self.dangers)
    }
}

/// The flag for `dangers`, naming each word; none for an empty list.
#[must_use]
pub fn danger_message(dangers: &[Danger]) -> Option<Message> {
    if dangers.is_empty() {
        return None;
    }
    let words = dangers
        .iter()
        .copied()
        .map(Danger::word)
        .collect::<Vec<_>>()
        .join(", ");
    Some(Message::TextDanger { words })
}

impl SelectNote {
    /// What the question says.
    #[must_use]
    pub fn message(&self) -> Message {
        Message::SelectQuestion {
            name: self.name.clone(),
        }
    }
}

/// Why an apply failed.
#[derive(Clone, Debug)]
pub struct ApplyError(pub Arc<apply::Error>);

impl ApplyError {
    /// What the user reads.
    #[must_use]
    pub fn message(&self) -> Message {
        self.0.message()
    }
}

/// How the question of an applied change was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answered {
    /// Keep: the change stays, and the preset is saved with it.
    Kept,
    /// The change was reverted: by Revert, by the countdown, or because its timer was lost.
    Reverted,
    /// Keep: the change stays, but the preset could not be saved with it; the changes stay unapplied in the preset.
    KeptUnsaved(Message),
    /// Keep came while a revert ran.
    Reverting,
    /// Keep or Revert failed; the record stays, so the timer or the next session reverts.
    Failed(Message),
}

impl Answered {
    /// What the user reads.
    #[must_use]
    pub fn message(&self) -> Option<Message> {
        match self {
            Self::Kept => None,
            Self::Reverted => Some(Message::ChangesReverted),
            Self::Reverting => Some(Message::ChangesReverting),
            Self::Failed(message) | Self::KeptUnsaved(message) => Some(message.clone()),
        }
    }
}

/// Why a change of the settings was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another program listens on this port; kanata could not.
    PortTaken(u16),
    /// A keyboard's own kanata has this port (ADR 0029).
    PortClaimed(u16),
    /// A change is on trial: the port and the kanata program wait until it is kept or reverted (ADR 0029).
    Pending,
}

impl Refused {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub const fn message(&self) -> Message {
        match self {
            Self::PortTaken(port) => Message::PortTaken { port: *port },
            Self::PortClaimed(port) => Message::PortClaimed { port: *port },
            Self::Pending => Message::ClaimPending,
        }
    }
}

/// Whether kanata's unit starts at login (#26), and why the last change of it did not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginUnit {
    /// The unit starts at login.
    pub enabled: bool,
    /// Why the last change was refused or failed, when it was; the state above is what the unit has.
    pub note: Option<Message>,
}

/// Where the recording of a macro by typing it stands (#69, [ADR 0039](../../../docs/adr/0039-record-macros-with-kanata-paused.md)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Recording {
    /// Not recording.
    #[default]
    Off,
    /// kanata is being stopped, so that the window reads the keys as the keyboard sends them.
    Pausing,
    /// The window reads the keys: kanata is stopped until the recording ends, when it starts again if it ran before.
    On,
}

/// The keyboards that may run a preset of their own, for the settings' section of them
/// ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct KeyboardClaims {
    /// The connected keyboards and the claimed ones, by name.
    pub rows: Vec<ClaimRow>,
    /// The machine's input devices could be read.
    pub readable: bool,
    /// A claim, a release or a switch of a keyboard's preset is under way, or a start or stop.
    pub busy: bool,
    /// The instance the window shows.
    pub shown: InstanceId,
}

/// One keyboard of [`KeyboardClaims`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimRow {
    /// The kernel's name of it, which a claim names.
    pub name: String,
    /// A device of that name is connected now.
    pub connected: bool,
    /// What a claim of the name takes, when it takes more than one keyboard device ([`Message::ClaimNodes`]).
    pub note: Option<Message>,
    /// It can be claimed: its name can be written in a config. A claimed one can always be released.
    pub claimable: bool,
    /// Its own kanata, when it has a preset of its own.
    pub own: Option<OwnKanata>,
}

/// The kanata of a claimed keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnKanata {
    /// Its instance.
    pub instance: InstanceId,
    /// The port it listens on.
    pub port: u16,
    /// The preset it runs.
    pub preset: Option<String>,
    /// It runs now.
    pub running: bool,
    /// It failed: systemd gave up on it.
    pub failed: bool,
    /// Why its last start failed, while it does not run; the row offers to start it again.
    pub problem: Option<Message>,
}

/// What the session tells the frontend.
#[derive(Clone, Debug)]
pub enum Event {
    /// Whether the app starts at login: at start-up, and after each change and answer of the desktop (#26).
    Autostart(AutostartState),
    /// Whether kanata's unit starts at login: at start-up and after each change (#26).
    UnitAtLogin(LoginUnit),
    /// What the desktop has of the global shortcuts: at start-up, and when it answers or the user assigns one (#27).
    Shortcuts(ShortcutsState),
    /// The active preset's changes and the countdown: once at start-up, after the keyboard view, and whenever they
    /// change.
    Changes(Changes),
    /// An apply ended: kanata runs the changes on trial, or why not.
    Applied(Result<Activated, ApplyError>),
    /// The question of an applied change was answered.
    Answered(Answered),
    /// kanata's state, whenever any of it changes.
    Kanata(KanataState),
    /// What the search for the kanata program found, once it ended (after [`Order::Show`], and again after a change
    /// of the kanata setting): the notice to show, or `None` when there is none. The first one is always sent; later
    /// ones only when they differ from the one before.
    Installation(Option<Notice>),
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
    /// The port kanata listens on while the settings name none: once at start-up, before the first settings.
    DefaultPort(u16),
    /// A change of the settings was refused, and the settings stay as they were; the [`Event::Settings`] after it says
    /// them again.
    SettingsRefused(Refused),
    /// The active keyboard layout and what its keys type: once at start-up, after the settings, and whenever the
    /// source's answer changes. The source is [`crate::Source::Fallback`] when none answered.
    Layout(Box<crate::Layout>),
    /// The keyboard access: once at start-up, after the keyboard view, when a run of the helper starts, and after it
    /// ends, read anew.
    Access(Access),
    /// The first-run checks: once at start-up, after the keyboard access and before the window shows, so the frontend
    /// knows whether its main page waits; then whenever any of them changes.
    Checks(Box<Checks>),
    /// A run of the helper ended, after the [`Event::Access`] it left; in a Flatpak, at once, with the host's commands.
    SetupEnded {
        verb: Verb,
        outcome: Outcome,
    },
    /// Undoing the setup ended, after the [`Event::Access`] that follows it ([`crate::Session::undo_setup`]).
    Undone(Undone),
    /// What the keyboard view shows: once at start-up, after the layout, and when the layout's labels, the shown layer,
    /// the changes or the settings change it, or a start ran another preset; the active preset is read at those times.
    /// Sent only when it differs from the one before.
    Keyboard(Box<KeyboardView>),
    /// The settings of the preset the window shows, with the machine's keyboards (#31): once at start-up, after the keyboard
    /// view, and whenever they change; `None` while there is no app preset to show. Changed with
    /// [`crate::Session::set_unmapped_keys`] and the others; whether they can be changed now is [`Changes::editable`].
    PresetSettings(Option<Box<crate::PresetSettings>>),
    /// The other `defcfg` options of the preset were refused, and why: an option the generator owns, a `danger-*` one, a
    /// value that is not one value, or an option listed twice. The preset keeps the options it had (#48).
    DefcfgRefused(Message),
    /// A change to the active preset's layers was refused, and why: a name that is empty or another layer's, or a place
    /// that is the base layer's.
    LayerRefused(Message),
    /// A change to the active preset's chords was refused, and why: too few or too many keys, the keys of another chord,
    /// or a chord that is gone (#43).
    ChordRefused(Message),
    /// A change to the active preset's leader sequences was refused, and why: no key or too many, or keys that start,
    /// or are the start of, another sequence's (#70).
    SequenceRefused(Message),
    /// The recording of a macro (#69) changed: kanata is being paused, it is paused and the keys are read, or the
    /// recording ended.
    Recording(Recording),
    /// The presets, with the active one and the selected one marked: once at start-up, after the changes, and whenever
    /// the list, a mark or whether it is locked changes.
    Presets(Box<PresetList>),
    /// The user picked another preset to show while the shown one has changes that are not applied: ask, and answer with
    /// [`crate::Session::select_confirmed`].
    ConfirmSelect(SelectNote),
    /// A change of the preset list was refused, and nothing changed.
    PresetRefused(PresetRefusal),
    /// A file was read as a keyboard geometry (#46, [`crate::Session::import_geometry`]): the keys that need a code.
    GeometryDraft(Box<GeometryDraft>),
    /// The file holds several layouts (QMK); ask which and import again with its name.
    GeometryChoose(Vec<String>),
    /// An import or a save of a keyboard geometry was refused, and nothing changed.
    GeometryRefused(Message),
    /// The geometry was saved under this id and name ([`crate::Session::save_geometry`]); it is in the picker.
    GeometrySaved(CustomLayout),
    /// A file was imported as the preset of this name ([`crate::Session::import_preset`]); [`Event::Presets`] follows.
    PresetImported(String),
    /// The name of the file to import is another preset's: ask for another and answer with
    /// [`crate::Session::import_preset_as`].
    ImportClash(ImportClash),
    /// The text preset `from` became the app preset `name` ([`crate::Session::convert_preset`]); [`Event::Presets`] follows.
    PresetConverted {
        from: String,
        name: String,
    },
    /// The text preset cannot become an app preset, and why ([`crate::Session::convert_preset`]); nothing changed.
    ConvertRefused(ConvertRefused),
    /// The preset was written to this file ([`crate::Session::export_preset`]).
    PresetExported {
        name: String,
        path: PathBuf,
    },
    /// The source of the layer kanata is on, while it runs a text preset (`None` when it does not, or the layer is not known):
    /// sent when it changes, asked for with each change of the layer.
    LayerText(Option<LayerText>),
    /// The text of a text preset, for the editor ([`crate::Session::open_text`]).
    TextOpened(TextOpened),
    /// What `kanata --check` said of a text ([`crate::Session::check_text`], [`crate::Session::run_text`]); nothing was
    /// run.
    TextChecked(TextChecked),
    /// The text was saved ([`crate::Session::save_text`], [`crate::Session::run_text`]).
    TextSaved(String),
    /// A text that uses `cmd` is about to run on a kanata that may have it: nothing runs until the user answers with
    /// [`crate::Session::switch_preset_confirmed`] or [`crate::Session::run_text_confirmed`].
    ConfirmDanger(DangerAsk),
    /// A text preset that uses `cmd` is about to run on the bundled kanata, which refuses it: the flag, before the run.
    TextWarned(TextWarned),
    /// The keyboards that may run a preset of their own (ADR 0029): once at start-up, and whenever they, their claims, the
    /// preset each runs or whether it runs change.
    Keyboards(Box<KeyboardClaims>),
    /// A claim, a release or a switch of a keyboard's preset was refused or failed, and why
    /// ([`crate::Session::claim_keyboard`], [`crate::Session::switch_keyboard_preset`]).
    KeyboardRefused(Message),
    /// The diagnostic report ([`kanata_gui_core::diagnostics`]), asked for by [`crate::Session::diagnostics`]: finished text
    /// the frontend puts on the clipboard.
    Diagnostics(String),
}
