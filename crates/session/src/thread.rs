//! The session thread and the threads it starts.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use kanata_gui_core::activate::{self, Activated, Setup, activate, active_file};
use kanata_gui_core::apply::RunningConfig;
use kanata_gui_core::autostart::{Close, StartWindow, on_close, start_window};
use kanata_gui_core::chords::{ChordChange, SequenceChange};
use kanata_gui_core::conflict::{self, ProcessLister};
use kanata_gui_core::defcfg_options::DefcfgOptions;
use kanata_gui_core::devices::Node;
use kanata_gui_core::diagnostics::{self, Facts};
use kanata_gui_core::edits::Edits;
use kanata_gui_core::first_run::{self, KanataCheck, LayoutCheck, Others};
use kanata_gui_core::geometry::{Draft, Library};
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kanata::tcp::{self, KanataLink};
use kanata_gui_core::keyboard::{KeyboardView, Mappings};
use kanata_gui_core::layout::{Layout as Geometry, LayoutId};
use kanata_gui_core::log;
use kanata_gui_core::preset::{Action, LayerId, MouseTimings, TapHoldTimings};
use kanata_gui_core::preset_settings::View as SettingsView;
use kanata_gui_core::sandbox::UinputSetup;
use kanata_gui_core::service::{
    Change, Scope, Service, ServiceError, Status, Systemd, SystemdError, UinputAccess, UnitChanges,
    unit_name,
};
use kanata_gui_core::settings::{Problem, Settings, Slot, State, WindowState};
use kanata_gui_core::setup::{Outcome, Verb};
use kanata_gui_core::shortcuts;
use kanata_gui_core::store::{Kind, Loaded, Store};
use kanata_gui_core::templates::Template;
use kanata_gui_core::text::{self, Message};
use kanata_gui_core::tray::{
    Facts as TrayFacts, Run as TrayRun, Section as TraySection, State as TrayState,
};
use kanata_gui_core::xkb::Names;

use crate::autostart::{Autostart, AutostartSeam, AutostartState};
use crate::layout::{Found, Layout, Source};
use crate::notify::{Notification, NotificationId, Notifier, NotifierSeam, NotifyEvent};
use crate::parts::{Find, Parts};
use crate::shortcuts::{ShortcutAction, ShortcutEvent, Shortcuts, ShortcutsSeam};
use crate::state::{
    Access, Answered, ApplyError, Changes, Checks, CustomLayout, Data, Event, KanataState,
    KeyboardClaims, LayerText, Link, LoginUnit, Notice, Order, QuitNote, Recording, Refused,
    StartError, StopError, Undone, Unit,
};
use crate::tray::{Tray, TrayEvent, TraySeam};

mod changes;
mod geometry;
mod keyboards;
mod live;
mod presets;
mod record;
mod settings;
mod setup;
mod unit;
mod window;

/// How long the thread that hands a seam's events over waits for one before it looks at whether it is to end.
const SEAM_LOOK: Duration = Duration::from_millis(100);

/// How long a run that asks for the tray only waits for the tray to be seen before it shows its window instead, and how
/// often it looks (#26).
const TRAY_WAIT: Duration = Duration::from_secs(3);
/// How often a run that waits for the tray host looks for it.
const TRAY_POLL: Duration = Duration::from_millis(50);
/// How often a run with its window hidden looks that the tray host is still there.
const HOST_WATCH: Duration = Duration::from_millis(500);

/// What the notification for a failure told, while the failures that follow it are the same burst.
struct Burst {
    reason: Message,
    /// The notification the server showed.
    id: Option<NotificationId>,
    /// The user dismissed it: the rest of the burst stays quiet.
    dismissed: bool,
}

#[derive(Default)]
struct Failures {
    /// Whether the unit was failed at the last look; none before the first.
    was_failed: Option<bool>,
    /// The burst, once the server showed its notification: a notification that was not shown leaves none.
    burst: Option<Burst>,
    /// A notification is on its way to the server, from a thread of its own.
    pending: bool,
    /// When a notification that was not shown is tried again, while the unit is still failed.
    retry_at: Option<Instant>,
    /// Since when the unit has been running with no failure between.
    calm_since: Option<Instant>,
}

/// The thread that hands a seam's events to the session's inputs.
struct Forwarder {
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

impl Forwarder {
    /// Ends the thread and waits for it.
    fn finish(self) {
        self.stop.store(true, Ordering::Relaxed);
        // why: an Err is the thread's panic, which the panic hook has already reported
        self.thread.join().ok();
    }
}

/// Hands the events of a seam, which come on a channel of the seam's own, to the session thread's inputs as `wrap` makes
/// them. A `Receiver` cannot be waited on beside the inputs, so the events cross by a thread of their own (ADR 0020).
fn forward<T: Send + 'static>(
    events: Receiver<T>,
    input: &Sender<Input>,
    wrap: fn(T) -> Input,
) -> Forwarder {
    let to = input.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let ending = stop.clone();
    let thread = thread::spawn(move || {
        while !ending.load(Ordering::Relaxed) {
            match events.recv_timeout(SEAM_LOOK) {
                Ok(event) => {
                    if to.send(wrap(event)).is_err() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    Forwarder { stop, thread }
}

/// The desktop's seams the session drives and the threads that hand their events over.
struct Seams {
    tray: Option<Arc<dyn Tray>>,
    notifier: Option<Arc<dyn Notifier>>,
    autostart: Option<Arc<dyn Autostart>>,
    shortcuts: Option<Arc<dyn Shortcuts>>,
    forwarders: Vec<Forwarder>,
}

/// Hands the events of the seams to the session's inputs, and returns the seams with the threads that do it.
fn forward_seams(
    tray: Option<TraySeam>,
    notifier: Option<NotifierSeam>,
    autostart: Option<AutostartSeam>,
    shortcuts: Option<ShortcutsSeam>,
    input: &Sender<Input>,
) -> Seams {
    let mut forwarders = Vec::new();
    let tray = tray.map(|seam| {
        forwarders.push(forward(seam.events, input, Input::Tray));
        seam.tray
    });
    let notifier = notifier.map(|seam| {
        forwarders.push(forward(seam.events, input, Input::Notify));
        seam.notifier
    });
    let autostart = autostart.map(|seam| {
        forwarders.push(forward(seam.events, input, Input::Autostart));
        seam.autostart
    });
    let shortcuts = shortcuts.map(|seam| {
        forwarders.push(forward(seam.events, input, Input::Shortcut));
        seam.shortcuts
    });
    Seams {
        tray,
        notifier,
        autostart,
        shortcuts,
        forwarders,
    }
}

/// kanata pushes its layer on connect, but a reconnect may follow a restart: asks, so the answer is the layer now.
fn ask_layer_on_connect(link: &BoxedLink, event: &tcp::Event) {
    if matches!(event, tcp::Event::Connected { .. }) {
        link.send(tcp::Command::RequestCurrentLayerName);
    }
}

/// What the search for the kanata program found, in words for the diagnostic report.
fn found_message(found: &Located) -> Message {
    match found {
        Located::Found {
            path,
            version,
            tcp_server: true,
            ..
        } => Message::DiagKanataFound {
            path: path.display().to_string(),
            version: version.to_string(),
        },
        other => StartError::NoKanata(other.clone()).message(),
    }
}

/// How often a link's thread looks whether it should stop.
const LINK_POLL: Duration = Duration::from_millis(50);

type BoxedLink = Box<dyn KanataLink + Send>;

/// What reaches the session thread: the frontend's commands and what the other threads report.
pub(crate) enum Input {
    Start,
    Stop,
    ChangeSettings(Settings),
    WindowState(WindowState),
    /// Quit was chosen.
    Quit,
    /// The window was closed: it hides when a tray host exists, else the app quits.
    WindowClosed,
    /// Turn the app's start at login on or off.
    SetAutostart(bool),
    /// The desktop answered a call of the autostart seam that waited.
    Autostart(AutostartState),
    /// Turn kanata's unit's start at login on or off.
    SetUnitAtLogin(bool),
    QuitConfirmed,
    /// A second launch asked for the window, with its activation token if it had one.
    Raise(Option<String>),
    /// Run the setup helper with this verb.
    Setup(Verb),
    /// Undo the setup: the unit, the data when asked, and the groups.
    Undo {
        delete_data: bool,
    },
    /// Assemble the diagnostic report.
    Diagnostics,
    /// Run the first-run checks again.
    CheckAgain,
    /// Clear the kanata the settings name, so the bundled one runs.
    UseBundledKanata,
    /// Stop and disable another kanata's user unit.
    StopOther(String),
    /// Write the physical layout the user picked to the settings.
    PickLayout(LayoutId),
    /// Write the imported keyboard geometry the user picked to the settings.
    PickCustomLayout(String),
    /// Read this KLE or QMK file as a keyboard geometry, the named layout of a QMK file with several.
    ImportGeometry(PathBuf, Option<String>),
    /// Save the draft as this name, with the evdev code of each key.
    SaveGeometry(String, Vec<Option<u16>>),
    /// Set whether the keyboard view follows kanata's active layer.
    SetFollowLayer(bool),
    /// Set the port kanata listens on; `None` is the default.
    SetPort(Option<u16>),
    /// Run the kanata program at this path.
    ChooseKanata(PathBuf),
    /// The checks' look with this generation ended: what it found, or nothing when its thread ended without an answer.
    Looked(u64, Option<(Located, Others)>),
    /// The stop of another kanata's unit ended.
    OtherStopped(String, Result<(), SystemdError>),
    /// The session was dropped.
    Halt,
    Started(Result<(Activated, BoxedLink), StartError>),
    Stopped(Result<(), StopError>),
    /// A run of the setup helper ended.
    SetupEnded(Verb, Outcome),
    /// Undoing the setup ended.
    UndoEnded(Undone),
    /// An event of the link with this generation.
    Link(u64, tcp::Event),
    /// The link with this generation closed its events.
    LinkEnded(u64),
    /// The watch with this generation heard systemd announce a change of the unit.
    UnitChanged(u64),
    /// The watch with this generation is over: the bus went away.
    UnitWatchEnded(u64),
    /// Set what a key of the shown layer does.
    SetKey(u16, Action),
    ShowLayer(LayerId),
    AddLayer(String),
    RenameLayer(LayerId, String),
    MoveLayer(LayerId, usize),
    DeleteLayer(LayerId),
    /// Set the preset's `process-unmapped-keys`.
    SetUnmappedKeys(bool),
    /// Have kanata leave this keyboard alone, or stop doing so.
    ExcludeKeyboard(String, bool),
    /// Set the timings a tap-hold takes that has none of its own.
    SetTapHoldTimings(TapHoldTimings),
    /// Set how long a one-shot waits for the next press.
    SetOneShotTimeout(u16),
    /// Set the wheel and pointer interval and distance a key takes that has none of its own.
    SetMouseTimings(MouseTimings),
    /// Set the other `defcfg` options of the preset (#48).
    SetDefcfgOptions(Box<DefcfgOptions>),
    /// Change the preset's chords (#43).
    ChangeChord(Box<ChordChange>),
    /// Change the preset's leader sequences (#70).
    ChangeSequence(Box<SequenceChange>),
    /// Pause kanata and read the keys for a macro (#69).
    StartRecording,
    /// End the recording, and start kanata again if it ran before.
    StopRecording,
    /// Read the machine's keyboards again.
    RefreshKeyboards,
    /// Give the keyboard of this name a kanata of its own, or give it back to the default one (ADR 0029).
    ClaimKeyboard(String, bool),
    /// Run this preset on the claimed keyboard's kanata of this instance.
    SwitchKeyboardPreset(InstanceId, String),
    /// Show this instance in the window: its unit, its link, its preset and its changes.
    ShowInstance(InstanceId),
    /// Start the claimed keyboard's kanata of this instance again, after it failed.
    StartKeyboard(InstanceId),
    /// A thread about the keyboards ended.
    KeyboardsDone(keyboards::KeyboardsDone),
    /// Show this preset; true once the user confirmed that the changes go.
    SelectPreset(String, bool),
    CreatePreset,
    /// Make a preset from this template.
    CreateFromTemplate(Template),
    DuplicatePreset(String),
    /// Make an app preset of this text preset.
    ConvertPreset(String),
    RenamePreset(String, String),
    DeletePreset(String),
    /// Run this preset in place of the active one, on trial.
    SwitchPreset(String),
    /// The tray reported what the user did with the item.
    Tray(TrayEvent),
    /// The desktop reported a global shortcut pressed, or the state of the shortcuts changed.
    Shortcut(ShortcutEvent),
    /// The notification server reported what the user did with a notification.
    Notify(NotifyEvent),
    /// The notification for a failure was sent: the id the server gave it, or none when nothing was shown.
    Notified(Message, Option<NotificationId>),
    /// Run this preset from the tray: no countdown is left to the user, and only a preset kept before runs.
    SwitchPresetFromTray(String),
    /// Make a preset of this JSON file, under this name or, with none, the file's own.
    ImportPreset(PathBuf, Option<String>),
    /// Write the preset to this file.
    ExportPreset(String, PathBuf),
    /// Make a text preset.
    CreateTextPreset,
    /// Open the text of this text preset.
    OpenText(String),
    /// Check this text for this text preset.
    CheckText(String, String),
    /// Save this text as this text preset's.
    SaveText(String, String),
    /// Run this text as the active text preset's.
    RunText(String, String),
    /// The user confirmed the question about a text that uses `cmd`: run the stored preset.
    SwitchPresetConfirmed(String),
    /// The same, for this draft of the active text preset.
    RunTextConfirmed(String, String),
    Apply,
    Discard,
    Keep,
    Revert,
    Applied(Result<(Activated, BoxedLink), ApplyError>),
    /// Keep, Revert or the revert of a lost timer ended; whether it held the unit (a revert does).
    Answered(Answered, bool),
}

/// The preset that was active before a switch, which is none when there was none.
struct SwitchFrom {
    previous: Option<String>,
    /// The switch came from the tray: Keep follows the apply at once, so no question is left to the user.
    keep_at_once: bool,
}

/// Sends its answer to the session thread, or `fallback` when dropped without one: the thread that holds it
/// panicked, and the session must not stay busy.
struct Answer {
    input: Sender<Input>,
    fallback: Option<Input>,
}

impl Answer {
    fn send(mut self, answer: Input) {
        self.fallback = None;
        // why: a failed send means the session was dropped, and nobody is left to tell
        self.input.send(answer).ok();
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(fallback) = self.fallback.take() {
            // why: as in send
            self.input.send(fallback).ok();
        }
    }
}

/// Tells the session thread each time systemd announces a change of the unit, until stopped or the watch is over.
fn announce(changes: &dyn UnitChanges, generation: u64, stop: &AtomicBool, input: &Sender<Input>) {
    while !stop.load(Ordering::Relaxed) {
        match changes.wait(LINK_POLL) {
            Change::Changed => {
                if input.send(Input::UnitChanged(generation)).is_err() {
                    break;
                }
            }
            Change::Quiet => {}
            Change::Ended => {
                // why: a failed send means the session was dropped, and nobody is left to tell
                input.send(Input::UnitWatchEnded(generation)).ok();
                break;
            }
        }
    }
}

/// What the session does once the start or stop under way ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterJob {
    Nothing,
    /// A change of the port or the kanata program came meanwhile: kanata restarts, if it runs.
    Restart,
    /// A start or a stop came while a claim, a release or the move of the old unit ran: it runs once that ends.
    Start,
    Stop,
}

/// A link's thread; dropping this stops it, and with it the link.
struct LinkHandle {
    generation: u64,
    stop: Arc<AtomicBool>,
    /// Commands for the link's own thread to send, which owns the link.
    ask: Sender<tcp::Command>,
}

impl Drop for LinkHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A watch's thread; dropping this stops it.
struct WatchHandle {
    generation: u64,
    stop: Arc<AtomicBool>,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// What the preset's settings told the frontend last (#31).
#[derive(PartialEq)]
enum SettingsSent {
    Never,
    NoPreset,
    Told(SettingsView),
}

#[derive(Default)]
struct ClaimStatus {
    /// A claim, a release, a start of one instance or the move of the old unit is under way.
    busy: bool,
    /// The keyboards with a preset of their own, as sent last.
    sent: Option<KeyboardClaims>,
}

struct Runner<S, E> {
    parts: Parts<Arc<S>>,
    input: Sender<Input>,
    emit: E,
    state: KanataState,
    published: Option<KanataState>,
    /// What the layout source said at the last poll; the layout is published when it changes.
    layout: Option<Found>,
    /// The layout published last, whose labels the keyboard view shows.
    labels: Option<Layout>,
    /// The imported keyboard geometry waiting for its keys' codes (#46).
    geometry_draft: Option<Draft>,
    /// The imported geometries in the library, read when first needed and again after a save.
    custom_layouts: Option<Vec<CustomLayout>>,
    /// The active preset as it was last read: what the keyboard view shows the actions of.
    preset: Option<Loaded>,
    /// The keyboard view sent last, and whether what it is made of changed since.
    keyboard: Option<KeyboardView>,
    keyboard_stale: bool,
    /// The user picked a physical layout the active preset is not moved to yet ([`Runner::follow_layout`]).
    layout_picked: bool,
    /// The machine's keyboards as last read, `None` when the list could not be read, and the settings sent last (#31).
    keyboards: Option<Vec<String>>,
    settings_sent: SettingsSent,
    /// The machine's input devices as last read, `None` when they could not be read (ADR 0029).
    nodes: Option<Vec<Node>>,
    /// The instance the window shows: the unit, the link, the preset and the changes are its (ADR 0029).
    shown: InstanceId,
    /// How every instance but the shown one ran at the last poll.
    own_runs: BTreeMap<InstanceId, keyboards::OwnRun>,
    /// Why the last start of an instance other than the shown one failed, while it does not run.
    own_problems: BTreeMap<InstanceId, Message>,
    claim_status: ClaimStatus,
    /// The source text of kanata's active layer, as the link last answered; shown only while kanata runs a text preset.
    layer_text: Option<LayerText>,
    /// The layer text sent last.
    layer_text_sent: Option<LayerText>,
    link: Option<LinkHandle>,
    /// The keyboard access as last read.
    access: Access,
    /// What the checks look for and found.
    looking: Looking,
    generation: u64,
    /// The watch on the unit, while there is one: the unit is read when it announces a change.
    watch: Option<WatchHandle>,
    /// The last tick: the layout is asked for and the link settled at each.
    ticked: Instant,
    /// The last read of the unit.
    polled: Instant,
    /// A start or stop ran since the journal was read: a failure now is a new one.
    journal_stale: bool,
    settings: Slot<Settings>,
    remembered: Slot<State>,
    /// The frontend's own window, when it keeps one.
    window: Option<Slot<WindowState>>,
    /// The port the link goes to: the one the last start used, or the setting at start-up. A change of the setting
    /// restarts kanata when it runs, and with it the link.
    link_port: u16,
    /// The file of the last `ConfigFileReload` heard since the last apply (ADR 0003): an apply restarts when kanata
    /// was reloaded from a file other than active.kbd.
    last_reload: Option<String>,
    /// The process whose config file was looked up: once per process, then the app follows `ConfigFileReload`
    /// (ADR 0003).
    config_pid: Option<u32>,
    /// The shown app preset with the user's changes; none for a text preset or none at all.
    edits: Option<Edits>,
    /// The layer of the active preset the keyboard view shows and a key change changes; none for the base layer.
    shown_layer: Option<LayerId>,
    /// The preset the window shows, when the user picked one other than the active one (#23).
    selected: Option<String>,
    /// The active preset as it was last read: the one a start runs.
    active: Option<String>,
    /// The preset list as read last, none once the store or a mark changed since; and the list sent last.
    listed: Option<kanata_gui_core::presets::List>,
    presets_sent: Option<kanata_gui_core::presets::List>,
    /// The preset the last start or apply ran, when this session ran one; else the remembered one is what runs.
    running_preset: Option<String>,
    /// While a switch of the active preset is on trial: the preset that was active (none when there was none), which a
    /// revert puts back and Keep has nothing to save for.
    switching_from: Option<SwitchFrom>,
    /// While the draft of a text preset runs on trial: its preset's name and the text, which Keep saves and a revert drops.
    trial_text: Option<(String, String)>,
    /// While a change is on trial: what `running_preset` and `running_kind` were before it, which a revert puts back.
    before_trial: Option<(Option<String>, Option<Kind>)>,
    /// The kind of that preset, when this session ran it: what wrote active.kbd. None while kanata runs what an earlier
    /// run of the app started.
    running_kind: Option<Kind>,
    /// The kind of the preset an apply runs on trial, which `running_kind` becomes when it works.
    trial_kind: Option<Kind>,
    /// The id of the revert record last seen (ADR 0025): with it a session whose record went reads how it ended.
    trial_id: Option<String>,
    /// The layer [`Runner::active_layer`] found when the keyboard view was last made.
    last_active: Option<LayerId>,
    /// The last active layer of kanata's seen, which the shown layer follows when the setting is on; cleared when the
    /// setting turns on, so the layer kanata is on shows at once.
    followed: Option<LayerId>,
    /// The changes as they are now, and as they were sent last.
    changes: Changes,
    changes_sent: Option<Changes>,
    /// When a record whose timer was lost was last reverted here.
    orphan_tried: Option<Instant>,
    /// What to do once the start or stop under way ends.
    after_job: AfterJob,
    /// The tray, when the desktop serves one, and the state it was shown last.
    tray: Option<Arc<dyn Tray>>,
    tray_sent: Option<kanata_gui_core::tray::State>,
    /// The notification server, when the desktop serves one, and what the session knows of the failure it told about.
    notifier: Option<Arc<dyn Notifier>>,
    failures: Failures,
    /// Starting the app at login, when the frontend offers it.
    autostart: Option<Arc<dyn Autostart>>,
    /// The global shortcuts, when the desktop serves them.
    shortcuts: Option<Arc<dyn Shortcuts>>,
    /// Whether the window is on screen, for a run that keeps it hidden while a tray host shows the app.
    presence: Presence,
    /// Where the recording of a macro stands (#69), and whether it stopped kanata, which its end starts again.
    recording: record::Capture,
}

/// What the checks look for and found: the kanata programs and the units that may be in the way.
struct Looking {
    /// What the last look found: the kanata a start would run, and every other kanata.
    kanata_check: KanataCheck,
    others: Others,
    /// Why the last stop of another kanata failed.
    stop_failed: Option<Message>,
    /// kanata's own config, as last looked for.
    kanata_config: Option<PathBuf>,
    /// The generation of the last look, whose answer is the one that counts, and of the last one answered: a look is
    /// under way while they differ.
    look: u64,
    answered: u64,
    /// A stop of another kanata's unit is under way.
    stopping: bool,
    /// The checks sent last.
    checks: Option<Checks>,
    /// The notice about the kanata program sent last.
    notice: Option<Notice>,
    /// What the last search for the kanata program found, for the diagnostic report.
    found: Option<Located>,
}

impl Looking {
    /// Nothing looked for yet.
    fn new() -> Self {
        Self {
            kanata_check: KanataCheck::Unusable {
                located: Located::NotFound {
                    searched: Vec::new(),
                },
                chosen: false,
            },
            others: Others::default(),
            stop_failed: None,
            kanata_config: None,
            look: 0,
            answered: 0,
            stopping: false,
            checks: None,
            notice: None,
            found: None,
        }
    }
}

/// Where the window is, in a run that may start with the tray only (#26).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presence {
    /// On screen, or ordered to be.
    Shown,
    /// Hidden while the tray host is given until the instant to show the item: its registration is on a thread of its own.
    Waiting(Instant),
    /// Hidden, and the tray is the way in: the window comes back when the host goes.
    Hidden,
}

/// The parts with the systemd shared, and without the seams, which the session holds apart.
fn share_systemd<S>(parts: Parts<S>) -> Parts<Arc<S>> {
    Parts {
        systemd: Arc::new(parts.systemd),
        sandbox: parts.sandbox,
        connect: parts.connect,
        kanata: parts.kanata,
        uinput: parts.uinput,
        setup: parts.setup,
        processes: parts.processes,
        keyboards: parts.keyboards,
        running_config: parts.running_config,
        uid: parts.uid,
        dirs: parts.dirs,
        home: parts.home,
        layout: parts.layout,
        default_port: parts.default_port,
        tick: parts.tick,
        safety: parts.safety,
        wait: parts.wait,
        ctl: parts.ctl,
        monotonic: parts.monotonic,
        journal_lines: parts.journal_lines,
        calm: parts.calm,
        retry: parts.retry,
        tray: None,
        notifier: None,
        autostart: None,
        shortcuts: None,
        launch: parts.launch,
        start: parts.start,
    }
}

pub(crate) fn spawn<S, E>(
    mut parts: Parts<S>,
    input: Sender<Input>,
    inputs: Receiver<Input>,
    emit: E,
) -> thread::JoinHandle<()>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event) + Send + 'static,
{
    let (seam, notes, auto, keys) = (
        parts.tray.take(),
        parts.notifier.take(),
        parts.autostart.take(),
        parts.shortcuts.take(),
    );
    let parts = share_systemd(parts);
    let seams = forward_seams(seam, notes, auto, keys, &input);
    thread::spawn(move || {
        let Seams {
            tray,
            notifier,
            autostart,
            shortcuts,
            forwarders,
        } = seams;
        let mut runner = Runner::new(parts, input, emit, (tray, notifier, autostart, shortcuts));
        runner.run(&inputs);
        forwarders.into_iter().for_each(Forwarder::finish);
    })
}

type SeamSet = (
    Option<Arc<dyn Tray>>,
    Option<Arc<dyn Notifier>>,
    Option<Arc<dyn Autostart>>,
    Option<Arc<dyn Shortcuts>>,
);

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    /// A session at its start: nothing read yet, the slots opened and the seams the desktop serves.
    fn new(
        parts: Parts<Arc<S>>,
        input: Sender<Input>,
        emit: E,
        (tray, notifier, autostart, shortcuts): SeamSet,
    ) -> Self {
        let settings = Slot::<Settings>::open(&parts.dirs.config);
        let remembered = Slot::open(&parts.dirs.state);
        let window = parts.dirs.window.as_deref().map(Slot::open);
        let link_port = settings.value().port.unwrap_or(parts.default_port);
        let access = Access {
            uinput: UinputAccess::NotMember,
            setup: parts.sandbox.uinput_setup(),
            busy: false,
        };
        Self {
            parts,
            input,
            emit,
            state: KanataState::default(),
            published: None,
            layout: None,
            labels: None,
            geometry_draft: None,
            custom_layouts: None,
            preset: None,
            keyboard: None,
            keyboard_stale: true,
            layout_picked: false,
            keyboards: None,
            settings_sent: SettingsSent::Never,
            nodes: None,
            shown: InstanceId::Default,
            own_runs: BTreeMap::new(),
            own_problems: BTreeMap::new(),
            claim_status: ClaimStatus::default(),
            layer_text: None,
            layer_text_sent: None,
            link: None,
            access,
            looking: Looking::new(),
            generation: 0,
            watch: None,
            ticked: Instant::now(),
            polled: Instant::now(),
            journal_stale: true,
            link_port,
            last_reload: None,
            config_pid: None,
            edits: None,
            shown_layer: None,
            selected: None,
            active: None,
            listed: None,
            presets_sent: None,
            running_preset: None,
            switching_from: None,
            trial_text: None,
            before_trial: None,
            running_kind: None,
            trial_kind: None,
            trial_id: None,
            last_active: None,
            followed: None,
            changes: Changes::default(),
            changes_sent: None,
            orphan_tried: None,
            after_job: AfterJob::Nothing,
            tray,
            tray_sent: None,
            notifier,
            failures: Failures::default(),
            autostart,
            shortcuts,
            presence: Presence::Shown,
            recording: record::Capture {
                phase: Recording::Off,
                resume: false,
            },
            settings,
            remembered,
            window,
        }
    }
}

impl<S, E> Runner<S, E>
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event),
{
    fn run(&mut self, inputs: &Receiver<Input>) {
        self.start_watch();
        self.poll();
        self.publish();
        let window = self.window.as_ref();
        for problem in [
            self.remembered.problem(),
            self.settings.problem(),
            window.and_then(Slot::problem),
        ]
        .into_iter()
        .flatten()
        {
            self.settings_problem(problem.clone());
        }
        (self.emit)(Event::DefaultPort(self.parts.default_port));
        (self.emit)(Event::Settings(self.settings.value().clone()));
        self.publish_autostart();
        self.start_shortcuts();
        self.publish_unit_login(None);
        self.read_preset();
        self.read_keyboards();
        self.watch_layout(true);
        self.publish_keyboard();
        self.publish_preset_settings();
        self.publish_keyboards();
        self.follow_countdown();
        self.publish_changes();
        self.publish_presets();
        self.publish_tray();
        self.read_access();
        // the first checks are whole before the window shows, so the frontend knows whether its main page waits; the look
        // is bounded by the search's timeout per candidate and the bus's own, and nothing is served before the window shows
        self.looking.kanata_config = first_run::kanata_config(&self.parts.dirs.kanata_config);
        let chosen = self.settings.value().kanata.clone();
        let (found, others) = look(
            &self.parts.kanata,
            chosen.as_deref(),
            &*self.parts.systemd,
            &*self.parts.processes,
            self.parts.uid,
        );
        self.looking.kanata_check = KanataCheck::new(found.clone(), chosen.is_some());
        self.note_found(&found);
        self.looking.others = others;
        self.migrate_unit();
        self.publish_checks();
        if let Some(window) = &self.window {
            (self.emit)(Event::Window(Order::Restore(*window.value())));
        }
        self.first_presence();
        // the first one is told even when there is nothing to show: the frontend knows the search ended
        self.looking.notice = Notice::of(&found);
        (self.emit)(Event::Installation(self.looking.notice.clone()));
        loop {
            let mut left = self.parts.tick.saturating_sub(self.ticked.elapsed());
            match self.presence {
                Presence::Shown => {}
                Presence::Waiting(_) => left = left.min(TRAY_POLL),
                Presence::Hidden => left = left.min(HOST_WATCH),
            }
            match inputs.recv_timeout(left) {
                Ok(Input::Halt) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(input) => self.handle(input),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.follow_presence();
            if self.ticked.elapsed() >= self.parts.tick {
                self.ticked = Instant::now();
                self.follow_unit();
                self.watch_layout(false);
                self.follow_countdown();
            }
            self.publish();
            self.publish_keyboard();
            self.publish_preset_settings();
            self.publish_keyboards();
            self.publish_changes();
            self.publish_presets();
            self.notify_failure();
            self.publish_tray();
            self.publish_checks();
        }
        if let Some(tray) = &self.tray {
            tray.hide();
        }
        // the notification of a failure that is still on the screen goes with the app
        if let Some(notifier) = &self.notifier
            && let Some(burst) = self.failures.burst.take()
            && !burst.dismissed
            && let Some(id) = burst.id
        {
            notifier.close(id);
        }
        // the seams' own helpers end with them
        self.tray = None;
        self.notifier = None;
        self.autostart = None;
        self.shortcuts = None;
    }

    /// Decides whether the window shows at the start: a run that asked for the tray only keeps it hidden when a tray host
    /// shows the icon, and waits for one for a moment when there is none yet ([`Runner::follow_presence`]), so the start-up
    /// events are not held back for it. The window of any other run shows now.
    fn first_presence(&mut self) {
        let start = self.parts.start;
        let host = self.tray.as_ref().map(|tray| tray.available());
        self.presence = match host {
            Some(host) if start.tray_only() => {
                if start_window(start, host) == StartWindow::Hidden {
                    Presence::Hidden
                } else {
                    Presence::Waiting(Instant::now() + TRAY_WAIT)
                }
            }
            _ => {
                (self.emit)(Event::Window(Order::Show));
                Presence::Shown
            }
        };
    }

    /// Shows the window of a hidden run when the tray host is gone, or when none appeared in time: the user must not be left
    /// with no way in (#26).
    fn follow_presence(&mut self) {
        let Some(host) = self.tray.as_ref().map(|tray| tray.available()) else {
            return;
        };
        match self.presence {
            Presence::Shown => {}
            Presence::Waiting(until) => {
                if host {
                    self.presence = Presence::Hidden;
                } else if Instant::now() >= until {
                    self.show_window();
                }
            }
            Presence::Hidden => {
                if !host {
                    self.show_window();
                }
            }
        }
    }

    fn show_window(&mut self) {
        self.presence = Presence::Shown;
        (self.emit)(Event::Window(Order::Show));
    }

    /// Brings the window up for the user, with the activation token of the launch that asked, if it had one.
    fn raise_window(&mut self, token: Option<String>) {
        self.presence = Presence::Shown;
        (self.emit)(Event::Window(Order::Raise(token)));
    }

    /// The window was closed: it hides while a tray host exists to show the app, else the app quits.
    fn window_closed(&mut self) {
        let host = self.tray.as_ref().is_some_and(|tray| tray.available());
        match on_close(host) {
            Close::Hide => {
                self.presence = Presence::Hidden;
                (self.emit)(Event::Window(Order::Hide));
            }
            Close::Quit => self.quit(),
        }
    }

    /// Tells the frontend whether the app starts at login.
    fn publish_autostart(&mut self) {
        if let Some(autostart) = &self.autostart {
            let state = autostart.state();
            self.heard_autostart(state);
        }
    }

    /// Tells the frontend what the desktop says of the start at login. In a Flatpak an answer of the portal, which cannot
    /// be asked again, is kept in `state.toml` first, so the next run starts from it.
    fn heard_autostart(&mut self, state: AutostartState) {
        let answer = match state {
            AutostartState::Enabled => Some(true),
            AutostartState::Disabled => Some(false),
            _ => None,
        };
        if let Some(on) = answer
            && self.parts.sandbox.is_flatpak()
            && self.remembered.value().autostart != on
        {
            let remembered = State {
                autostart: on,
                ..self.remembered.value().clone()
            };
            if let Err(problem) = self.remembered.set(remembered) {
                self.settings_problem(problem);
            }
        }
        (self.emit)(Event::Autostart(state));
    }

    /// Turns the app's start at login on or off; the state, which may be pending, goes to the frontend at once.
    fn set_autostart(&mut self, on: bool) {
        if let Some(autostart) = &self.autostart {
            autostart.set(on, &self.parts.launch);
        }
        self.publish_autostart();
    }

    /// Tells the frontend whether kanata's unit starts at login, with `note` when the last change did not happen. A unit whose
    /// state cannot be read shows as off with the reason.
    fn publish_unit_login(&self, note: Option<Message>) {
        let (enabled, note) = match self.default_service().is_enabled() {
            Ok(enabled) => (enabled, note),
            Err(e) => (false, note.or_else(|| Some(login_failed(&e)))),
        };
        (self.emit)(Event::UnitAtLogin(LoginUnit { enabled, note }));
    }

    /// Enables or disables kanata's unit at login.
    fn set_unit_at_login(&self, on: bool) {
        let service = self.default_service();
        let done = if on {
            self.enable_at_login(&service)
        } else {
            self.kit()
                .disable_keyboards()
                .and_then(|()| service.disable())
                .map_err(|e| login_failed(&e))
        };
        if let Err(note) = &done {
            log::warn(&text::english(note));
        }
        self.publish_unit_login(done.err());
    }

    /// Enables the unit with the kanata the last search found and the config of the active preset, which is written as a
    /// start writes it though nothing starts: kanata need not have run from the app before.
    fn enable_at_login(&self, service: &Service<Arc<S>>) -> Result<(), Message> {
        let Some(Located::Found { path, .. }) = &self.looking.found else {
            return Err(Message::LoginUnitNoKanata);
        };
        let setup = Setup {
            kanata: path.clone(),
            state_dir: self.parts.dirs.state.clone(),
            instance: InstanceId::Default,
            devices: self.devices_of(InstanceId::Default),
            port: self.port(),
            layout: self.layout_check().current(),
            wait: self.parts.wait,
        };
        let store = Store::open(&self.parts.dirs.config)
            .map_err(|e| login_failed(&activate::Error::Store(e)))?;
        activate::prepare(
            &store,
            &setup,
            self.remembered.value().active_preset.as_deref(),
        )
        .map_err(|e| login_failed(&e))?;
        service
            .enable(&activate::unit_spec(&setup))
            .map_err(|e| login_failed(&e))?;
        // every claimed keyboard's kanata starts at login with the default one (ADR 0029)
        self.kit()
            .enable_keyboards(&store, path)
            .map_err(|e| login_failed(&e))
    }

    /// Shows the tray's state when it differs from the one shown last.
    fn publish_tray(&mut self) {
        let Some(tray) = self.tray.clone() else {
            return;
        };
        let list = self.list();
        // the icon shows the worst state of the instances (ADR 0029)
        let run = match self.state.unit {
            _ if self.any_failed() => TrayRun::Failed,
            Unit::Running | Unit::Starting => TrayRun::On,
            _ => TrayRun::Off,
        };
        let sections = self.tray_sections();
        let state = TrayState::of(&TrayFacts {
            run,
            busy: self.state.busy || self.changes.busy,
            layer: self.state.layer.as_deref(),
            presets: &list,
            kept: &self.remembered.value().kept,
            sections: &sections,
        });
        if self.tray_sent.as_ref() != Some(&state) {
            tray.show(&state);
            self.tray_sent = Some(state);
        }
    }

    /// The tray's section of each instance, while a keyboard has a preset of its own; none otherwise.
    fn tray_sections(&self) -> Vec<TraySection> {
        let claims = &self.settings.value().keyboards;
        if claims.is_empty() {
            return Vec::new();
        }
        let state = self.remembered.value();
        let active = |instance| {
            state
                .active(instance)
                .or_else(|| state.active(InstanceId::Default))
                .map(str::to_owned)
        };
        std::iter::once(TraySection {
            instance: InstanceId::Default,
            keyboard: None,
            active: active(InstanceId::Default),
        })
        .chain(claims.iter().map(|claim| TraySection {
            instance: claim.id(),
            keyboard: Some(claim.name.clone()),
            active: active(claim.id()),
        }))
        .collect()
    }

    /// Starts kanata, or stops it when it runs: the tray's run item and the toggle shortcut.
    fn toggle_run(&mut self) {
        if self.state.unit.is_up() {
            self.stop();
        } else {
            self.start();
        }
    }

    /// Registers the global shortcuts with the desktop, which answers on its own time, and tells the frontend what it has
    /// so far.
    fn start_shortcuts(&mut self) {
        if let Some(shortcuts) = &self.shortcuts {
            shortcuts.bind(&ShortcutAction::ALL);
            (self.emit)(Event::Shortcuts(shortcuts.state()));
        }
    }

    /// Does what the desktop reported of the global shortcuts.
    fn shortcut_event(&mut self, event: ShortcutEvent) {
        match event {
            ShortcutEvent::Changed(state) => (self.emit)(Event::Shortcuts(state)),
            ShortcutEvent::Activated(ShortcutAction::Toggle) => self.toggle_run(),
            ShortcutEvent::Activated(action) => {
                let list = self.list();
                let kept = self.remembered.value().kept.clone();
                let forward = action == ShortcutAction::NextPreset;
                // why: the tray's way, with no countdown: only the presets the tray offers, so none the user never kept
                if let Some(name) = shortcuts::step(&list, &kept, forward) {
                    self.switch_from_shortcut(name);
                }
            }
        }
    }

    /// Tells the user once when the unit enters `failed`, and not again for the failures of the same burst: the ones
    /// systemd's restarts make, with the same reason or after the user dismissed the notification. A different reason
    /// replaces the notification. A failure that the first poll finds is not told when the window shows (it shows the
    /// failure), but is when the window starts hidden. A clean stop, the emergency exit included, is `Stopped`, which tells
    /// nothing and ends the burst; so does kanata running on for [`Parts::calm`]. The call to the server is made by a thread
    /// of its own, and a notification that was not shown is tried again after [`Parts::retry`] while the unit is failed.
    fn notify_failure(&mut self) {
        let Some(notifier) = self.notifier.clone() else {
            return;
        };
        let reason = match &self.state.unit {
            Unit::Failed { reason, .. } => Some(reason.message()),
            _ => None,
        };
        let before = self.failures.was_failed.replace(reason.is_some());
        match &self.state.unit {
            Unit::Stopped | Unit::NotInstalled => self.end_burst(&notifier),
            Unit::Running => {
                let since = *self.failures.calm_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= self.parts.calm {
                    self.end_burst(&notifier);
                }
            }
            _ => self.failures.calm_since = None,
        }
        let Some(reason) = reason else {
            self.failures.retry_at = None;
            return;
        };
        // the first look at a run whose window starts hidden is the only way the user hears of a failure that is already there
        let first_while_hidden = before.is_none() && self.presence != Presence::Shown;
        let again = self
            .failures
            .retry_at
            .is_some_and(|at| Instant::now() >= at);
        if before != Some(false) && !first_while_hidden && !again {
            return;
        }
        let replaces = match &self.failures.burst {
            _ if self.failures.pending => return,
            Some(burst) if burst.dismissed || burst.reason == reason => return,
            Some(burst) => burst.id,
            None => None,
        };
        self.failures.retry_at = None;
        self.failures.pending = true;
        let notification = Notification {
            title: text::show(&Message::NotifyFailedTitle).text,
            body: text::show(&reason).text,
            action: Some(text::show(&Message::NotifyShow).text),
            replaces,
        };
        let input = self.input.clone();
        thread::spawn(move || {
            let id = notifier.notify(&notification);
            // why: the session ended, and nobody is left to hear the answer
            input.send(Input::Notified(reason, id)).ok();
        });
    }

    /// The server answered the notification for a failure.
    fn notified(&mut self, reason: Message, id: Option<NotificationId>) {
        self.failures.pending = false;
        if id.is_some() {
            self.failures.burst = Some(Burst {
                reason,
                id,
                dismissed: false,
            });
        } else {
            self.failures.retry_at = Some(Instant::now() + self.parts.retry);
        }
    }

    /// The failures of the burst are over: its notification goes, from a thread of its own.
    fn end_burst(&mut self, notifier: &Arc<dyn Notifier>) {
        self.failures.calm_since = None;
        if let Some(burst) = self.failures.burst.take()
            && !burst.dismissed
            && let Some(id) = burst.id
        {
            let notifier = notifier.clone();
            thread::spawn(move || notifier.close(id));
        }
    }

    /// Does what the user did with the notification.
    fn notify_event(&mut self, event: NotifyEvent) {
        let Some(burst) = &mut self.failures.burst else {
            return;
        };
        match event {
            NotifyEvent::Action { id, token } if burst.id == Some(id) => self.raise_window(token),
            NotifyEvent::Dismissed(id) if burst.id == Some(id) => burst.dismissed = true,
            _ => {}
        }
    }

    /// Does what the user chose on the tray.
    fn tray_event(&mut self, event: TrayEvent) {
        match event {
            TrayEvent::Activate | TrayEvent::Open => self.raise_window(None),
            TrayEvent::Toggle => self.toggle_run(),
            TrayEvent::Preset(instance, name) => {
                if self.show_instance(instance) {
                    self.handle_presets(Input::SwitchPresetFromTray(name));
                }
            }
            TrayEvent::Quit => self.quit(),
        }
    }

    /// The physical layout: the one the settings hold, or the guess from the published layout.
    fn layout_check(&self) -> LayoutCheck {
        let fallback = Names::fallback();
        let names = self.labels.as_ref().map_or(&fallback, |l| &l.names);
        LayoutCheck {
            chosen: self.settings.value().layout,
            guess: first_run::guess_layout(names),
        }
    }

    /// The imported keyboard geometries (#46), by name; the library is read once and again after a save.
    fn custom_layouts(&mut self) -> Vec<CustomLayout> {
        let config = &self.parts.dirs.config;
        self.custom_layouts
            .get_or_insert_with(|| {
                Library::new(config)
                    .list()
                    .into_iter()
                    .map(|stored| CustomLayout {
                        id: stored.id,
                        name: stored.layout.name,
                    })
                    .collect()
            })
            .clone()
    }

    /// The id of the imported geometry the settings name, when the library has it.
    fn custom_chosen(&mut self) -> Option<String> {
        let id = self.settings.value().custom_layout.clone()?;
        self.custom_layouts()
            .iter()
            .any(|c| c.id == id)
            .then_some(id)
    }

    /// The imported geometry the settings name, when the library has it.
    fn custom_geometry(&self) -> Option<Geometry> {
        let id = self.settings.value().custom_layout.as_deref()?;
        Library::new(&self.parts.dirs.config).get(id)
    }

    /// The physical layout in use: the imported geometry the settings name, or the built-in layout `chosen`.
    fn layout_in_use(&self, chosen: LayoutId) -> Geometry {
        self.custom_geometry()
            .unwrap_or_else(|| Geometry::builtin(chosen))
    }

    /// Sends the checks when they differ from the ones sent last.
    fn publish_checks(&mut self) {
        let checks = Checks {
            kanata: self.looking.kanata_check.clone(),
            access: self.access.clone(),
            others: self.looking.others.clone(),
            stop_failed: self.looking.stop_failed.clone(),
            layout: self.layout_check(),
            custom_layouts: self.custom_layouts(),
            custom_chosen: self.custom_chosen(),
            config: self.looking.kanata_config.clone(),
            busy: self.looking.look != self.looking.answered || self.looking.stopping,
        };
        if self.looking.checks.as_ref() != Some(&checks) {
            self.looking.checks = Some(checks.clone());
            (self.emit)(Event::Checks(Box::new(checks)));
        }
    }

    /// Looks again, on its own thread, for the kanata to run and for other kanata; kanata's own config is looked for at
    /// once. A look under way is left to end, and its answer ignored.
    fn look_again(&mut self) {
        self.looking.look += 1;
        self.looking.kanata_config = first_run::kanata_config(&self.parts.dirs.kanata_config);
        let (find, chosen, systemd, processes, uid, generation) = (
            self.parts.kanata.clone(),
            self.settings.value().kanata.clone(),
            self.parts.systemd.clone(),
            self.parts.processes.clone(),
            self.parts.uid,
            self.looking.look,
        );
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::Looked(generation, None)),
        };
        thread::spawn(move || {
            let found = look(&find, chosen.as_deref(), &*systemd, &*processes, uid);
            answer.send(Input::Looked(generation, Some(found)));
        });
    }

    /// Keeps what a look found for the diagnostic report, and logs it.
    fn note_found(&mut self, found: &Located) {
        log::info(&format!(
            "kanata program: {}",
            text::english(&found_message(found))
        ));
        self.looking.found = Some(found.clone());
    }

    /// Takes what the look with `generation` found, when it is the last one; `None` keeps what the one before found.
    fn looked(&mut self, generation: u64, found: Option<(Located, Others)>) {
        if generation != self.looking.look {
            return;
        }
        self.looking.answered = generation;
        if let Some((found, others)) = found {
            let chosen = self.settings.value().kanata.is_some();
            self.looking.kanata_check = KanataCheck::new(found.clone(), chosen);
            self.note_found(&found);
            self.looking.others = others;
            self.tell_installation(&found);
        }
    }

    /// Stops and disables another kanata's user unit on its own thread, then looks again.
    fn stop_other(&mut self, unit: String) {
        // only a unit the checks offered to stop, and one at a time
        let offered = self
            .looking
            .others
            .found
            .iter()
            .any(|other| other.stop_unit.as_ref() == Some(&unit));
        if self.looking.stopping || !offered {
            return;
        }
        self.looking.stopping = true;
        let systemd = self.parts.systemd.clone();
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::OtherStopped(
                unit.clone(),
                Err(SystemdError(
                    "the stop's thread ended without an answer".to_owned(),
                )),
            )),
        };
        thread::spawn(move || {
            let result = conflict::stop_and_disable(&*systemd, &unit);
            answer.send(Input::OtherStopped(unit, result));
        });
    }

    /// Reads the unit when its watch is silent for `safety`, or at every tick while there is none and a new one is
    /// not possible; otherwise only makes or drops the link to match what was read last.
    fn follow_unit(&mut self) {
        let started = self.watch.is_none() && self.start_watch();
        if started || self.watch.is_none() || self.polled.elapsed() >= self.parts.safety {
            self.poll();
        } else {
            self.settle_link();
        }
    }

    /// Starts following the unit's announcements; whether a watch is running now. The unit is read once after it
    /// starts, since a change before it is missed.
    fn start_watch(&mut self) -> bool {
        let Ok(Some(changes)) = self
            .parts
            .systemd
            .watch_unit(Scope::User, &unit_name(self.shown))
        else {
            return false;
        };
        self.generation += 1;
        let generation = self.generation;
        let stop = Arc::new(AtomicBool::new(false));
        self.watch = Some(WatchHandle {
            generation,
            stop: stop.clone(),
        });
        let input = self.input.clone();
        thread::spawn(move || announce(changes.as_ref(), generation, &stop, &input));
        true
    }

    /// Asks the layout source and publishes the layout when its answer is not the one published, or when `first`.
    fn watch_layout(&mut self, first: bool) {
        let found = self.parts.layout.active();
        if first || found != self.layout {
            let layout = Layout::resolve(found.as_ref());
            (self.emit)(Event::Layout(Box::new(layout.clone())));
            self.labels = Some(layout);
            self.layout = found;
            self.keyboard_stale = true;
        }
    }

    /// Reads the shown preset again: the one the user selected, or the active one, which a start would run. A selected
    /// preset that cannot be loaded any more is dropped for the active one. A store that cannot be read, or holds no
    /// preset the app can read, leaves none, and the view shows every key as its cap says, as the default preset would.
    fn read_preset(&mut self) {
        let wanted = self.active_preset();
        self.listed = None;
        let store = Store::open(&self.parts.dirs.config).ok();
        self.active = store
            .as_ref()
            .and_then(|store| store.resolve_active(wanted.as_deref()).ok().flatten());
        let picked = self
            .selected
            .take()
            .filter(|name| Some(name) != self.active.as_ref());
        let read = store.and_then(|store| {
            let selected = picked.and_then(|name| {
                let loaded = store.load(&name).ok()?;
                self.selected = Some(name.clone());
                Some((name, loaded))
            });
            selected.or_else(|| {
                let name = self.active.clone()?;
                store.load(&name).ok().map(|loaded| (name, loaded))
            })
        });
        // a change on trial keeps its edits, which Keep saves; changes to the same preset are kept too: a start or a
        // revert does not drop what the user did
        if self.changes.busy || self.changes.revert_in.is_some() {
            self.preset = read.map(|(_, loaded)| loaded);
            self.keyboard_stale = true;
            return;
        }
        let edits = self.edits.take();
        self.edits = if let Some((name, Loaded::App(preset))) = &read {
            // another preset shows its base layer first
            if edits.as_ref().is_none_or(|edits| edits.name() != name) {
                self.shown_layer = None;
            }
            match edits {
                Some(edits) if edits.name() == name && edits.is_dirty() => Some(edits),
                _ => Some(Edits::new(name.clone(), preset.clone())),
            }
        } else {
            self.shown_layer = None;
            None
        };
        self.forget_missing_layer();
        self.preset = read.map(|(_, loaded)| loaded);
        self.keyboard_stale = true;
    }

    /// Moves the active preset to the physical layout the user picked, as a change to apply (ADR 0037). While another
    /// preset is shown or a change is on trial, no change is taken: the move waits.
    fn follow_layout(&mut self) {
        if !self.layout_picked
            || self.changes.busy
            || self.changes.revert_in.is_some()
            || !self.shows_active()
        {
            return;
        }
        self.layout_picked = false;
        let (layout, custom) = (self.layout_check().current(), self.custom_geometry());
        // a text preset, or none, shows the picked layout as it is
        if let Some(edits) = &mut self.edits
            && edits.change_layout(layout, custom)
        {
            self.keyboard_stale = true;
        }
    }

    /// Sends the keyboard view when what it is made of changed and the view with it.
    fn publish_keyboard(&mut self) {
        self.follow_layout();
        self.follow_active_layer();
        if !self.keyboard_stale {
            return;
        }
        let Some(labels) = &self.labels else {
            return;
        };
        self.keyboard_stale = false;
        let active = self.last_active;
        let chosen = self.layout_check().current();
        let in_use = self.layout_in_use(chosen);
        let (geometry, mappings) = match (&self.preset, &self.edits) {
            (Some(Loaded::App(_)), Some(edits)) => (
                edits.edited().geometry(),
                Mappings::Preset {
                    preset: edits.edited(),
                    layer: self.shown_layer,
                },
            ),
            (Some(Loaded::App(preset)), None) => (
                preset.geometry(),
                Mappings::Preset {
                    preset,
                    layer: self.shown_layer,
                },
            ),
            (Some(Loaded::Text(_)), _) => (in_use, Mappings::Text),
            (None, _) => (in_use, Mappings::Identity),
        };
        let mut view = KeyboardView::new(&geometry, &labels.labels, mappings);
        for tab in &mut view.layers {
            tab.active = Some(tab.id) == active;
        }
        if self.keyboard.as_ref() != Some(&view) {
            self.keyboard = Some(view.clone());
            (self.emit)(Event::Keyboard(Box::new(view)));
        }
    }

    /// Reads the machine's keyboards, for the preset's settings page (#31); a list that cannot be read is told once in the
    /// log and shown as unreadable.
    fn read_keyboards(&mut self) {
        self.keyboards = match self.parts.keyboards.keyboards() {
            Ok(keyboards) => Some(keyboards),
            Err(e) => {
                log::warn(&format!("the keyboards cannot be listed: {e}"));
                None
            }
        };
        self.read_nodes();
    }

    /// Sends the settings of the preset the window shows, with the keyboards, when they differ from the ones sent last.
    fn publish_preset_settings(&mut self) {
        let view = self
            .edits
            .as_ref()
            .map(|edits| SettingsView::new(edits.edited(), self.keyboards.as_deref()));
        let now = view
            .clone()
            .map_or(SettingsSent::NoPreset, SettingsSent::Told);
        if self.settings_sent != now {
            self.settings_sent = now;
            (self.emit)(Event::PresetSettings(view.map(Box::new)));
        }
    }

    /// The port kanata listens on: the setting, or the default.
    fn port(&self) -> u16 {
        self.settings
            .value()
            .port
            .unwrap_or(self.parts.default_port)
    }

    /// Tells the frontend what a search found, when it is not what it was told before.
    fn tell_installation(&mut self, found: &Located) {
        let notice = Notice::of(found);
        if self.looking.notice != notice {
            self.looking.notice.clone_from(&notice);
            (self.emit)(Event::Installation(notice));
        }
    }

    /// Makes `settings` the settings, unless the port they name is one another program listens on. A new port or kanata
    /// program restarts a kanata that runs, so the unit is rewritten with it; a new program is looked at again.
    fn change_settings(&mut self, mut settings: Settings) {
        // the claims change only by a claim or a release, which start and stop their kanatas (ADR 0029)
        settings
            .keyboards
            .clone_from(&self.settings.value().keyboards);
        let new_kanata = settings.kanata != self.settings.value().kanata;
        let port = settings.port.unwrap_or(self.parts.default_port);
        let new_port = port != self.port();
        // the kanata that runs holds the port it was started on, so going back to it is not a conflict
        let ours =
            self.shown == InstanceId::Default && self.state.unit.is_up() && port == self.link_port;
        let refused = if (new_port || new_kanata) && self.on_trial() {
            // a revert would put back an instance's files written before the change (ADR 0029)
            Some(Refused::Pending)
        } else if new_port && settings.keyboards.iter().any(|c| c.port == port) {
            Some(Refused::PortClaimed(port))
        } else if new_port && !ours && activate::port_in_use(port) {
            Some(Refused::PortTaken(port))
        } else {
            None
        };
        if let Some(refused) = refused {
            (self.emit)(Event::SettingsRefused(refused));
            (self.emit)(Event::Settings(self.settings.value().clone()));
            return;
        }
        let follows = settings.follow_layer && !self.settings.value().follow_layer;
        if let Err(problem) = self.settings.set(settings) {
            self.settings_problem(problem);
        }
        if follows {
            // turned on: the layer kanata is on shows now, not at its next change
            self.last_active = None;
            self.followed = None;
        }
        (self.emit)(Event::Settings(self.settings.value().clone()));
        self.read_preset();
        if new_kanata {
            self.look_again();
        }
        if new_port || new_kanata {
            self.restart_if_up();
        }
    }

    /// One setting changed, the others kept.
    fn change_one(&mut self, input: Input) {
        let mut settings = self.settings.value().clone();
        match input {
            Input::UseBundledKanata => settings.kanata = None,
            Input::PickLayout(layout) => {
                self.layout_picked = true;
                settings.layout = Some(layout);
                settings.custom_layout = None;
            }
            Input::PickCustomLayout(id) => {
                self.layout_picked = true;
                // a built-in layout stands behind it, so the layout counts as picked
                settings.layout.get_or_insert(self.layout_check().current());
                settings.custom_layout = Some(id);
            }
            Input::SetFollowLayer(on) => settings.follow_layer = on,
            Input::SetPort(port) => settings.port = port,
            Input::ChooseKanata(path) => settings.kanata = Some(path),
            _ => return,
        }
        self.change_settings(settings);
    }

    /// Restarts kanata when it runs, so the unit takes the settings; after the start or stop under way, if there is one.
    fn restart_if_up(&mut self) {
        if self.state.busy {
            self.after_job = AfterJob::Restart;
        } else if self.state.unit.is_up() {
            self.start();
        }
    }

    /// Restarts kanata for a change of the settings that came while a start or stop was under way.
    fn restart_pending_change(&mut self) {
        match std::mem::replace(&mut self.after_job, AfterJob::Nothing) {
            AfterJob::Nothing => {}
            AfterJob::Restart => self.restart_if_up(),
            AfterJob::Start => self.start(),
            AfterJob::Stop => self.stop(),
        }
    }

    /// Remembers the preset a start ran.
    fn remember(&mut self, preset: &str) {
        self.set_active(Some(preset.to_owned()));
    }

    /// Remembers that the preset `name` was kept: the tray offers it from now on (ADR 0022).
    pub(super) fn mark_kept(&mut self, name: &str) {
        if self.remembered.value().kept.iter().any(|kept| kept == name) {
            return;
        }
        let mut state = self.remembered.value().clone();
        state.kept.push(name.to_owned());
        if let Err(problem) = self.remembered.set(state) {
            self.settings_problem(problem);
        }
    }

    /// Changes the names of the kept presets with `change`, and writes them when they differ.
    pub(super) fn change_kept(&mut self, change: impl FnOnce(&mut Vec<String>)) {
        let mut state = self.remembered.value().clone();
        change(&mut state.kept);
        if let Err(problem) = self.remembered.set(state) {
            self.settings_problem(problem);
        }
    }

    /// Remembers the shown instance's active preset, or that there is none.
    fn set_active(&mut self, active_preset: Option<String>) {
        let mut state = self.remembered.value().clone();
        state.set_active(self.shown, active_preset);
        if let Err(problem) = self.remembered.set(state) {
            self.settings_problem(problem);
        }
    }

    /// Remembers the window's size, or only that it is maximized: a maximized window's size is the screen's, and the one
    /// to restore is the size it had before.
    fn remember_window(&mut self, reported: WindowState) {
        let Some(window) = &mut self.window else {
            return;
        };
        let remembered = if reported.maximized {
            WindowState {
                maximized: true,
                ..*window.value()
            }
        } else {
            reported
        };
        if let Err(problem) = window.set(remembered) {
            self.settings_problem(problem);
        }
    }

    /// The diagnostic report, from what the session holds now: nothing is read anew, so it is made at once.
    fn diagnostics(&self) -> String {
        let words = self.state.words();
        let facts = Facts {
            flatpak: self.parts.sandbox.is_flatpak(),
            kanata: self
                .looking
                .found
                .as_ref()
                .map_or(Message::DiagKanataSearching, found_message),
            unit: words.unit,
            failure: words.failure,
            link: words.link,
            layer: words.layer,
            access: self.access.message(),
            preset: self.remembered.value().active_preset.clone(),
            settings: self.settings.value().clone(),
            layout_source: self
                .labels
                .as_ref()
                .map_or(Source::Fallback, |layout| layout.source)
                .report(),
            journal: words.journal,
        };
        let home = (!self.parts.home.as_os_str().is_empty()).then_some(self.parts.home.as_path());
        diagnostics::report(&facts, home)
    }

    /// Logs a file that cannot be trusted or written, and tells the frontend.
    fn settings_problem(&self, problem: Problem) {
        log::warn(&problem.to_string());
        (self.emit)(Event::SettingsProblem(problem));
    }

    /// The service of the shown instance.
    fn service(&self) -> Service<Arc<S>> {
        self.default_service().for_instance(self.shown)
    }

    /// The service of the default instance, which the start at login and the undo go by.
    fn default_service(&self) -> Service<Arc<S>> {
        Service::new(self.parts.systemd.clone(), self.parts.dirs.units.clone())
            .in_sandbox(self.parts.sandbox.clone())
    }

    /// The port the shown instance listens on.
    fn shown_port(&self) -> u16 {
        self.settings
            .value()
            .claim(self.shown)
            .map_or_else(|| self.port(), |claim| claim.port)
    }

    /// The preset the shown instance runs: its own, else the default instance's, which a keyboard's starts on.
    pub(super) fn active_preset(&self) -> Option<String> {
        let state = self.remembered.value();
        state
            .active(self.shown)
            .or_else(|| state.active(InstanceId::Default))
            .map(str::to_owned)
    }

    /// The kind of the stored preset `name`, when the store has it.
    pub(super) fn kind_of(&self, name: &str) -> Option<Kind> {
        Store::open(&self.parts.dirs.config)
            .and_then(|store| store.list())
            .ok()
            .and_then(|entries| entries.into_iter().find(|e| e.name == name))
            .map(|e| e.kind)
    }

    /// Hands an input to the area that takes it.
    fn handle(&mut self, input: Input) {
        match input {
            Input::Halt => {}
            input @ (Input::Start
            | Input::Stop
            | Input::Started(_)
            | Input::Stopped(_)
            | Input::Link(..)
            | Input::LinkEnded(_)
            | Input::UnitChanged(_)
            | Input::UnitWatchEnded(_)
            | Input::SetUnitAtLogin(_)) => self.handle_unit(input),
            Input::StartRecording => self.start_recording(),
            Input::StopRecording => self.stop_recording(),
            input @ (Input::ChangeSettings(_)
            | Input::UseBundledKanata
            | Input::PickLayout(_)
            | Input::PickCustomLayout(_)
            | Input::SetPort(_)
            | Input::SetFollowLayer(_)
            | Input::ChooseKanata(_)
            | Input::RefreshKeyboards
            | Input::Diagnostics) => self.handle_settings(input),
            input @ (Input::ImportGeometry(..) | Input::SaveGeometry(..)) => {
                self.handle_geometry(input);
            }
            input @ (Input::ClaimKeyboard(..)
            | Input::SwitchKeyboardPreset(..)
            | Input::ShowInstance(_)
            | Input::StartKeyboard(_)
            | Input::KeyboardsDone(_)) => self.handle_keyboards(input),
            input @ (Input::Setup(_)
            | Input::SetupEnded(..)
            | Input::Undo { .. }
            | Input::UndoEnded(_)
            | Input::CheckAgain
            | Input::StopOther(_)
            | Input::Looked(..)
            | Input::OtherStopped(..)) => self.handle_setup(input),
            input @ (Input::WindowState(_)
            | Input::Quit
            | Input::QuitConfirmed
            | Input::WindowClosed
            | Input::Raise(_)
            | Input::SetAutostart(_)
            | Input::Autostart(_)
            | Input::Tray(_)
            | Input::Shortcut(_)
            | Input::Notify(_)
            | Input::Notified(..)) => self.handle_window(input),
            input @ (Input::SetKey(..)
            | Input::ShowLayer(_)
            | Input::AddLayer(_)
            | Input::RenameLayer(..)
            | Input::MoveLayer(..)
            | Input::DeleteLayer(_)
            | Input::SetUnmappedKeys(_)
            | Input::ExcludeKeyboard(..)
            | Input::SetTapHoldTimings(_)
            | Input::SetOneShotTimeout(_)
            | Input::SetMouseTimings(_)
            | Input::SetDefcfgOptions(_)
            | Input::ChangeChord(_)
            | Input::ChangeSequence(_)
            | Input::Apply
            | Input::Discard
            | Input::Keep
            | Input::Revert
            | Input::Applied(_)
            | Input::Answered(..)) => self.handle_changes(input),
            input @ (Input::SelectPreset(..)
            | Input::CreatePreset
            | Input::CreateFromTemplate(_)
            | Input::DuplicatePreset(_)
            | Input::ConvertPreset(_)
            | Input::RenamePreset(..)
            | Input::DeletePreset(_)
            | Input::SwitchPreset(_)
            | Input::SwitchPresetFromTray(_)
            | Input::ImportPreset(..)
            | Input::ExportPreset(..)
            | Input::CreateTextPreset
            | Input::OpenText(_)
            | Input::CheckText(..)
            | Input::SaveText(..)
            | Input::RunText(..)
            | Input::SwitchPresetConfirmed(_)
            | Input::RunTextConfirmed(..)) => self.handle_presets(input),
        }
    }

    /// A start ended.
    fn started(&mut self, result: Result<(Activated, BoxedLink), StartError>) {
        match &result {
            Ok((activated, _)) => {
                log::info(&format!("started kanata on preset {}", activated.preset));
            }
            Err(e) => log::error(&format!("start failed: {e}")),
        }
        self.state.busy = false;
        let result = result.map(|(activated, link)| {
            self.remember(&activated.preset);
            self.mark_kept(&activated.preset);
            self.running_preset = Some(activated.preset.clone());
            self.running_kind = self.kind_of(&activated.preset);
            // the unit runs its active file now
            self.last_reload = None;
            self.config_pid = None;
            self.read_preset();
            self.adopt(link);
            self.state.link = Link::Connected {
                version: activated.version.clone(),
            };
            self.state.layer = Some(activated.layer.clone());
            activated
        });
        self.poll();
        self.publish();
        (self.emit)(Event::Started(result));
        self.restart_pending_change();
    }

    /// Reads the keyboard access anew and sends it.
    fn read_access(&mut self) {
        self.access.uinput = (self.parts.uinput)();
        (self.emit)(Event::Access(self.access.clone()));
    }

    /// Runs the setup helper on its own thread, since pkexec waits for the user's password; in a Flatpak, answers with
    /// the host's commands at once ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)).
    fn set_up(&mut self, verb: Verb) {
        if self.access.busy {
            return;
        }
        if let UinputSetup::HostCommands(commands) = &self.access.setup {
            let outcome = match (verb, self.parts.sandbox.uinput_removal_on_host()) {
                (Verb::Remove, Some(removal)) => Outcome::OnHostRemoval(removal),
                _ => Outcome::OnHost(commands.clone()),
            };
            (self.emit)(Event::SetupEnded { verb, outcome });
            return;
        }
        self.access.busy = true;
        (self.emit)(Event::Access(self.access.clone()));
        let setup = self.parts.setup.clone();
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::SetupEnded(
                verb,
                Outcome::Failed("the setup's thread ended without an answer".to_owned()),
            )),
        };
        thread::spawn(move || answer.send(Input::SetupEnded(verb, setup(verb))));
    }

    /// Takes the end of the stop of another kanata's unit: why it failed, if it did, and the checks run again.
    fn other_stopped(&mut self, unit: String, result: Result<(), SystemdError>) {
        self.looking.stopping = false;
        self.looking.stop_failed = result.err().map(|e| Message::CheckStopFailed {
            unit,
            detail: e.to_string(),
        });
        self.look_again();
    }

    /// Takes the end of an undo: what it left is read again, and the frontend is told.
    fn undone(&mut self, undone: Undone) {
        self.state.busy = false;
        self.access.busy = false;
        // the instances are gone: the window shows the default one again
        if self.shown != InstanceId::Default {
            self.point_at(InstanceId::Default);
            self.running_preset = None;
            self.running_kind = None;
        }
        self.poll();
        self.publish();
        if undone.data == Data::Deleted {
            // why: reading the store would make its directory again
            self.preset = None;
            // the deleted state's active and kept presets are gone with it, and the settings' claims; a later write must not
            // bring them back
            self.remembered = Slot::open(&self.parts.dirs.state);
            self.settings = Slot::open(&self.parts.dirs.config);
            (self.emit)(Event::Settings(self.settings.value().clone()));
            self.selected = None;
            self.active = None;
            self.listed = None;
            self.keyboard_stale = true;
        } else {
            self.read_preset();
        }
        self.publish_keyboard();
        self.read_access();
        (self.emit)(Event::Undone(undone));
    }

    /// Undoes the setup on its own thread: the unit, then the presets and settings when asked, then the groups, whose
    /// helper waits for the user's password. Each step runs whatever the one before it did.
    fn undo(&mut self, delete_data: bool) {
        if self.access.busy || self.state.busy {
            return;
        }
        self.access.busy = true;
        self.state.busy = true;
        self.journal_stale = true;
        self.drop_link();
        self.publish();
        (self.emit)(Event::Access(self.access.clone()));
        let service = self.default_service();
        let kit = self.kit();
        let setup = self.parts.setup.clone();
        let on_host = self.parts.sandbox.uinput_removal_on_host();
        let dirs = [
            Some(self.parts.dirs.config.clone()),
            Some(self.parts.dirs.state.clone()),
            self.parts.dirs.window.clone(),
        ];
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::UndoEnded(Undone {
                unit: Err(Arc::new(ServiceError::Io(io::Error::other(
                    "the undo's thread ended without an answer",
                )))),
                data: Data::Kept,
                access: Outcome::Failed("the undo's thread ended without an answer".to_owned()),
            })),
        };
        thread::spawn(move || {
            let unit = kit
                .remove_keyboards()
                .and_then(|()| service.uninstall())
                .map_err(Arc::new);
            let data = if delete_data {
                delete_all(dirs.into_iter().flatten())
            } else {
                Data::Kept
            };
            let access = on_host.map_or_else(|| setup(Verb::Remove), Outcome::OnHostRemoval);
            answer.send(Input::UndoEnded(Undone { unit, data, access }));
        });
    }

    /// Quits at once when kanata surely does not run, and asks first otherwise.
    fn quit(&mut self) {
        // a recording stopped kanata, which runs again before the app goes
        self.stop_recording();
        // the last poll may be a tick old
        self.poll();
        self.publish();
        let order = if self.changes.asks_before_leaving() {
            Order::ConfirmQuit(QuitNote::UnappliedChanges)
        } else if !self.state.quit_leaves_kanata() {
            Order::Quit { code: 0 }
        } else if self.state.busy || matches!(self.state.unit, Unit::Unknown | Unit::Unreachable(_))
        {
            Order::ConfirmQuit(QuitNote::KanataMayKeepRunning)
        } else {
            Order::ConfirmQuit(QuitNote::KanataKeepsRunning)
        };
        (self.emit)(Event::Window(order));
    }

    /// Starts kanata on its own thread: the activation waits on systemd and on kanata.
    fn start(&mut self) {
        // a thread about the keyboards rewrites the instances: the start waits for it (ADR 0029)
        if self.claim_status.busy {
            self.after_job = AfterJob::Start;
            return;
        }
        // a start runs the stored preset, which would drop a change on trial that Keep then saves
        if self.state.busy || self.changes.busy || self.changes.revert_in.is_some() {
            return;
        }
        self.state.busy = true;
        self.journal_stale = true;
        // a restart ends the connection anyway, and the activation makes the link it waits on
        self.drop_link();
        let service = self.service();
        let parts = &self.parts;
        let (find, chosen, uinput, connect) = (
            parts.kanata.clone(),
            self.settings.value().kanata.clone(),
            parts.uinput.clone(),
            parts.connect.clone(),
        );
        let (config, state_dir, wait) = (
            parts.dirs.config.clone(),
            parts.dirs.state.clone(),
            parts.wait,
        );
        let (port, layout) = (self.shown_port(), self.layout_check().current());
        self.link_port = port;
        let wanted = self.active_preset();
        let (instance, devices) = (self.shown, self.devices_of(self.shown));
        let kit = self.kit();
        let to = self.input.clone();
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::Started(Err(StartError::Interrupted))),
        };
        thread::spawn(move || {
            let result = match find(chosen.as_deref()) {
                Located::Found {
                    path,
                    tcp_server: true,
                    ..
                } => Store::open(&config)
                    .map_err(activate::Error::Store)
                    .and_then(|store| {
                        let uinput = uinput();
                        // an older app's single unit, which a change on trial kept, moves once the change is answered
                        kit.migrate(&path, &uinput);
                        let setup = Setup {
                            kanata: path,
                            state_dir,
                            instance,
                            devices,
                            port,
                            layout,
                            wait,
                        };
                        let started = activate(
                            &store,
                            &service,
                            || connect(port),
                            &setup,
                            wanted.as_deref(),
                            &uinput,
                        );
                        // the other instances start whether the shown one did or not (ADR 0029)
                        let others = kit.start_others(&store, &setup.kanata, &uinput, instance);
                        // why: a failed send means the session was dropped, and nobody is left to tell
                        to.send(Input::KeyboardsDone(keyboards::KeyboardsDone::Started(
                            others,
                        )))
                        .ok();
                        started
                    })
                    .map_err(|e| StartError::Activate(Arc::new(e))),
                other => Err(StartError::NoKanata(other)),
            };
            answer.send(Input::Started(result));
        });
    }

    fn stop(&mut self) {
        if self.claim_status.busy {
            self.after_job = AfterJob::Stop;
            return;
        }
        if self.state.busy {
            return;
        }
        self.state.busy = true;
        self.journal_stale = true;
        self.drop_link();
        let kit = self.kit();
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::Stopped(Err(StopError::Interrupted))),
        };
        thread::spawn(move || {
            let result = kit.stop_all().map_err(|e| StopError::Service(Arc::new(e)));
            answer.send(Input::Stopped(result));
        });
    }

    /// Reads the unit's state, and makes or drops the link to match it.
    fn poll(&mut self) {
        self.polled = Instant::now();
        let service = self.service();
        let read = service.status_with_pid();
        let pid = read.as_ref().map_or(0, |(_, pid)| *pid);
        self.state.unit = match read.map(|(status, _)| status) {
            Ok(status @ Status::Failed { .. }) => {
                // the journal is read once per failure, not at every poll; a read that failed is tried again
                let journal = match &self.state.unit {
                    Unit::Failed { journal, .. } if !self.journal_stale && !journal.is_empty() => {
                        journal.clone()
                    }
                    _ => service.journal_or_reason(self.parts.journal_lines),
                };
                self.journal_stale = false;
                Unit::from_status(status, journal)
            }
            Ok(status) => Unit::from_status(status, Vec::new()),
            Err(ServiceError::Systemd(e)) => Unit::Unreachable(e),
            Err(e) => Unit::Unreachable(SystemdError(e.to_string())),
        };
        self.read_config(pid);
        self.poll_keyboards();
        self.settle_link();
    }

    /// Finds out once per process of kanata whether it runs active.kbd or a file the app did not write (a unit edited by
    /// hand, a command line with no config): kanata's protocol cannot be asked, so the command line of its process is,
    /// from `/proc`, which a Flatpak cannot read for the host's pids (nothing is known there). A foreign config marks
    /// the next apply as a restart, as a `ConfigFileReload` from elsewhere does. `pid` is the unit's, from the poll's
    /// own read; a read that said nothing is tried again at the next poll.
    fn read_config(&mut self, pid: u32) {
        if self.parts.sandbox.is_flatpak() || self.state.busy {
            return;
        }
        if !self.state.unit.is_up() {
            self.config_pid = None;
            self.last_reload = None;
            return;
        }
        // a pid of 0 is a unit that has not forked its process yet
        if pid == 0 || self.config_pid == Some(pid) {
            return;
        }
        let foreign = match (self.parts.running_config)(pid) {
            RunningConfig::Unknown => return,
            RunningConfig::File(path)
                if path == self.parts.dirs.state.join(active_file(self.shown)) =>
            {
                None
            }
            RunningConfig::File(path) => Some(path.to_string_lossy().into_owned()),
            // kanata's own default path, a name no reload of ours can match
            RunningConfig::Default => Some("(kanata's default config)".to_owned()),
        };
        // a new process knows nothing of the reloads the last one heard
        if self.config_pid.replace(pid).is_some() {
            self.last_reload = None;
        }
        if let Some(path) = foreign {
            log::info(&format!("kanata runs {path}, not active.kbd"));
            self.last_reload = Some(path);
        }
    }

    /// Makes or drops the link to match the unit's state.
    fn settle_link(&mut self) {
        // a start or stop handles the link itself; systemd out of reach says nothing about kanata
        if self.state.busy || matches!(self.state.unit, Unit::Unknown | Unit::Unreachable(_)) {
            return;
        }
        match (self.state.unit.is_up(), self.link.is_some()) {
            (true, false) => {
                let link = (self.parts.connect)(self.link_port);
                self.adopt(link);
                self.state.link = Link::Connecting;
            }
            (false, true) => self.drop_link(),
            _ => {}
        }
    }

    /// Follows `link` on its own thread, as the current link.
    fn adopt(&mut self, link: BoxedLink) {
        self.generation += 1;
        let stop = Arc::new(AtomicBool::new(false));
        let (ask, asked) = channel();
        self.link = Some(LinkHandle {
            generation: self.generation,
            stop: stop.clone(),
            ask,
        });
        let (generation, input) = (self.generation, self.input.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                while let Ok(command) = asked.try_recv() {
                    link.send(command);
                }
                let go_on = match link.events().recv_timeout(LINK_POLL) {
                    Ok(event) => {
                        ask_layer_on_connect(&link, &event);
                        input.send(Input::Link(generation, event)).is_ok()
                    }
                    Err(RecvTimeoutError::Timeout) => true,
                    Err(RecvTimeoutError::Disconnected) => {
                        // why: a failed send means the session was dropped, and nobody is left to tell
                        input.send(Input::LinkEnded(generation)).ok();
                        false
                    }
                };
                if !go_on {
                    break;
                }
            }
        });
    }

    fn is_current(&self, generation: u64) -> bool {
        self.link
            .as_ref()
            .is_some_and(|l| l.generation == generation)
    }

    fn drop_link(&mut self) {
        self.link = None;
        self.state.link = Link::Off;
        self.state.layer = None;
        self.layer_text = None;
    }

    /// Asks kanata for the source of its active layer, while it runs a text preset: that is what the keyboard page shows
    /// of one, since the app does not read a text preset's layers (#29).
    fn ask_layer_text(&self) {
        if self.running_kind == Some(Kind::Text)
            && let Some(link) = &self.link
        {
            // why: a failed send means the link's thread ended, and with it the link
            link.ask.send(tcp::Command::RequestCurrentLayerInfo).ok();
        }
    }

    /// Sends the layer's text when it differs from the one sent last; none unless kanata runs a text preset.
    fn publish_layer_text(&mut self) {
        let shown = if self.running_kind == Some(Kind::Text) {
            self.layer_text.clone()
        } else {
            None
        };
        if shown != self.layer_text_sent {
            self.layer_text_sent.clone_from(&shown);
            (self.emit)(Event::LayerText(shown));
        }
    }

    fn hear(&mut self, event: tcp::Event) {
        match event {
            tcp::Event::Connected { version, .. } => {
                self.state.link = Link::Connected { version };
                self.ask_layer_text();
            }
            tcp::Event::Disconnected => {
                self.state.link = Link::Lost;
                self.state.layer = None;
                self.layer_text = None;
            }
            tcp::Event::TooOld { version } => {
                self.state.link = Link::Foreign { version };
                self.state.layer = None;
                self.layer_text = None;
            }
            tcp::Event::LayerChange { name } | tcp::Event::CurrentLayerName { name } => {
                self.state.layer = Some(name);
                self.ask_layer_text();
            }
            tcp::Event::CurrentLayerInfo { name, cfg_text } => {
                self.layer_text = Some(LayerText {
                    layer: name,
                    text: cfg_text,
                });
            }
            tcp::Event::ConfigFileReload { path } => {
                log::info(&format!("kanata reloaded {path}"));
                self.last_reload = Some(path);
            }
            _ => {}
        }
    }

    /// Sends kanata's state when it changed since it was last sent.
    fn publish(&mut self) {
        self.publish_layer_text();
        if self.published.as_ref() != Some(&self.state) {
            if self.published.as_ref().map(|p| &p.unit) != Some(&self.state.unit) {
                log::info(&format!(
                    "unit: {}",
                    text::english(&self.state.unit.message())
                ));
            }
            self.published = Some(self.state.clone());
            (self.emit)(Event::Kanata(self.state.clone()));
        }
    }
}

/// Deletes the directories, each with what is in it; one that is not there is already gone. Every one is tried, and the
/// first failure is reported.
fn delete_all(dirs: impl Iterator<Item = PathBuf>) -> Data {
    let mut failed = None;
    for dir in dirs {
        match fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                failed.get_or_insert_with(|| format!("{}: {e}", dir.display()));
            }
        }
    }
    failed.map_or(Data::Deleted, Data::Failed)
}

/// Looks for the kanata a start would run (`chosen` is the one the settings name) and for other kanata. Both block: the
/// candidates run, and systemd is asked.
fn look<S: Systemd>(
    find: &Find,
    chosen: Option<&Path>,
    systemd: &S,
    processes: &(dyn ProcessLister + Send + Sync),
    uid: u32,
) -> (Located, Others) {
    let others = first_run::others(&conflict::detect(systemd, processes, uid, &[]));
    (find(chosen), others)
}

/// The note of a change of kanata's start at login that did not happen, with the system's reason.
fn login_failed(e: &impl std::fmt::Display) -> Message {
    Message::LoginUnitFailed {
        detail: e.to_string(),
    }
}
