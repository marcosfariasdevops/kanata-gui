//! The session thread and the threads it starts.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use kanata_gui_core::activate::{self, Activated, Setup, activate};
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kanata::tcp::{self, KanataLink};
use kanata_gui_core::keyboard::{KeyboardView, Mappings};
use kanata_gui_core::layout::Layout as Geometry;
use kanata_gui_core::sandbox::UinputSetup;
use kanata_gui_core::service::{
    Change, Scope, Service, ServiceError, Status, Systemd, SystemdError, UNIT_NAME, UinputAccess,
    UnitChanges,
};
use kanata_gui_core::settings::{Settings, Slot, State, WindowState};
use kanata_gui_core::setup::{Outcome, Verb};
use kanata_gui_core::store::{Loaded, Store};

use crate::layout::{Found, Layout};
use crate::parts::Parts;
use crate::state::{
    Access, Data, Event, KanataState, Link, Notice, Order, QuitNote, StartError, StopError, Undone,
    Unit,
};

/// How often a link's thread looks whether it should stop.
const LINK_POLL: Duration = Duration::from_millis(50);

type BoxedLink = Box<dyn KanataLink + Send>;

/// What reaches the session thread: the frontend's commands and what the other threads report.
pub(crate) enum Input {
    Start,
    Stop,
    ChangeSettings(Settings),
    WindowState(WindowState),
    /// The window was closed or Quit was chosen.
    Quit,
    QuitConfirmed,
    /// A second launch asked for the window, with its activation token if it had one.
    Raise(Option<String>),
    /// Run the setup helper with this verb.
    Setup(Verb),
    /// Undo the setup: the unit, the data when asked, and the groups.
    Undo {
        delete_data: bool,
    },
    /// The session was dropped.
    Halt,
    Started(Result<(Activated, BoxedLink), StartError>),
    Stopped(Result<(), StopError>),
    /// What the search for kanata, which the search with this number started, found.
    Located(u64, Located),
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

/// A link's thread; dropping this stops it, and with it the link.
struct LinkHandle {
    generation: u64,
    stop: Arc<AtomicBool>,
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
    /// The active preset as it was last read: what the keyboard view shows the actions of.
    preset: Option<Loaded>,
    /// The keyboard view sent last, and whether what it is made of changed since.
    keyboard: Option<KeyboardView>,
    keyboard_stale: bool,
    link: Option<LinkHandle>,
    /// The keyboard access as last read.
    access: Access,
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
    /// The searches for kanata started so far; only the answer of the last one counts.
    searches: u64,
    /// Whether the first search ended and was told.
    told: bool,
    /// The notice about the kanata program sent last.
    notice: Option<Notice>,
    /// The port the link goes to: the one the last start used, or the setting at start-up. A change of the setting
    /// is for the next start.
    link_port: u16,
}

pub(crate) fn spawn<S, E>(parts: Parts<S>, input: Sender<Input>, inputs: Receiver<Input>, emit: E)
where
    S: Systemd + Send + Sync + 'static,
    E: Fn(Event) + Send + 'static,
{
    let parts = Parts {
        systemd: Arc::new(parts.systemd),
        sandbox: parts.sandbox,
        connect: parts.connect,
        kanata: parts.kanata,
        uinput: parts.uinput,
        setup: parts.setup,
        dirs: parts.dirs,
        layout: parts.layout,
        default_port: parts.default_port,
        tick: parts.tick,
        safety: parts.safety,
        wait: parts.wait,
        journal_lines: parts.journal_lines,
    };
    thread::spawn(move || {
        let settings = Slot::<Settings>::open(&parts.dirs.config);
        let remembered = Slot::open(&parts.dirs.state);
        let window = parts.dirs.window.as_deref().map(Slot::open);
        let link_port = settings.value().port.unwrap_or(parts.default_port);
        let access = Access {
            uinput: UinputAccess::NotMember,
            setup: parts.sandbox.uinput_setup(),
            busy: false,
        };
        let mut runner = Runner {
            parts,
            input,
            emit,
            state: KanataState::default(),
            published: None,
            layout: None,
            labels: None,
            preset: None,
            keyboard: None,
            keyboard_stale: true,
            link: None,
            access,
            generation: 0,
            watch: None,
            ticked: Instant::now(),
            polled: Instant::now(),
            journal_stale: true,
            link_port,
            searches: 0,
            told: false,
            notice: None,
            settings,
            remembered,
            window,
        };
        runner.run(&inputs);
    });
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
            (self.emit)(Event::SettingsProblem(problem.clone()));
        }
        (self.emit)(Event::Settings(self.settings.value().clone()));
        self.read_preset();
        self.watch_layout(true);
        self.publish_keyboard();
        self.read_access();
        if let Some(window) = &self.window {
            (self.emit)(Event::Window(Order::Restore(*window.value())));
        }
        (self.emit)(Event::Window(Order::Show));
        self.search();
        loop {
            let left = self.parts.tick.saturating_sub(self.ticked.elapsed());
            match inputs.recv_timeout(left) {
                Ok(Input::Halt) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(input) => self.handle(input),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.ticked.elapsed() >= self.parts.tick {
                self.ticked = Instant::now();
                self.follow_unit();
                self.watch_layout(false);
            }
            self.publish();
            self.publish_keyboard();
        }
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
        let Ok(Some(changes)) = self.parts.systemd.watch_unit(Scope::User, UNIT_NAME) else {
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

    /// Reads the active preset again: the one a start would run. A store that cannot be read, or holds no preset the app
    /// can read, leaves none, and the view shows every key as its cap says, as the default preset would.
    fn read_preset(&mut self) {
        let wanted = self.remembered.value().active_preset.clone();
        self.preset = Store::open(&self.parts.dirs.config).ok().and_then(|store| {
            let name = store.resolve_active(wanted.as_deref()).ok()??;
            store.load(&name).ok()
        });
        self.keyboard_stale = true;
    }

    /// Sends the keyboard view when what it is made of changed and the view with it.
    fn publish_keyboard(&mut self) {
        if !self.keyboard_stale {
            return;
        }
        let Some(labels) = &self.labels else {
            return;
        };
        self.keyboard_stale = false;
        let chosen = self.settings.value().layout;
        let (geometry, mappings) = match &self.preset {
            Some(Loaded::App(preset)) => (
                preset.layout,
                Mappings::Preset {
                    preset,
                    live_layer: self.state.layer.as_deref(),
                },
            ),
            Some(Loaded::Text(_)) => (chosen, Mappings::Text),
            None => (chosen, Mappings::Identity),
        };
        let view = KeyboardView::new(&Geometry::builtin(geometry), &labels.labels, mappings);
        if self.keyboard.as_ref() != Some(&view) {
            self.keyboard = Some(view.clone());
            (self.emit)(Event::Keyboard(Box::new(view)));
        }
    }

    /// The port kanata listens on: the setting, or the default.
    fn port(&self) -> u16 {
        self.settings
            .value()
            .port
            .unwrap_or(self.parts.default_port)
    }

    /// Looks for the kanata program on a thread of its own, since running the candidates takes a while.
    fn search(&mut self) {
        self.searches += 1;
        let (number, find, chosen) = (
            self.searches,
            self.parts.kanata.clone(),
            self.settings.value().kanata.clone(),
        );
        let answer = Answer {
            input: self.input.clone(),
            fallback: None,
        };
        thread::spawn(move || answer.send(Input::Located(number, find(chosen.as_deref()))));
    }

    /// Tells the frontend what a search found, when it is not what it was told before.
    fn located(&mut self, number: u64, found: &Located) {
        if number != self.searches {
            return;
        }
        let notice = Notice::of(found);
        // the first answer is told even when there is nothing to show: the frontend knows the search ended
        if !self.told || self.notice != notice {
            self.told = true;
            self.notice.clone_from(&notice);
            (self.emit)(Event::Installation(notice));
        }
    }

    fn change_settings(&mut self, settings: Settings) {
        let before = self.settings.value().kanata.clone();
        if let Err(problem) = self.settings.set(settings) {
            (self.emit)(Event::SettingsProblem(problem));
        }
        (self.emit)(Event::Settings(self.settings.value().clone()));
        self.read_preset();
        if self.settings.value().kanata != before {
            self.search();
        }
    }

    /// Remembers the preset a start ran.
    fn remember(&mut self, preset: &str) {
        let state = State {
            active_preset: Some(preset.to_owned()),
        };
        if let Err(problem) = self.remembered.set(state) {
            (self.emit)(Event::SettingsProblem(problem));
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
            (self.emit)(Event::SettingsProblem(problem));
        }
    }

    fn service(&self) -> Service<Arc<S>> {
        Service::new(self.parts.systemd.clone(), self.parts.dirs.units.clone())
            .in_sandbox(self.parts.sandbox.clone())
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Start => self.start(),
            Input::Stop => self.stop(),
            Input::ChangeSettings(settings) => self.change_settings(settings),
            Input::WindowState(state) => self.remember_window(state),
            Input::Halt => {}
            Input::Quit => self.quit(),
            Input::Raise(token) => (self.emit)(Event::Window(Order::Raise(token))),
            Input::QuitConfirmed => (self.emit)(Event::Window(Order::Quit { code: 0 })),
            Input::Setup(verb) => self.set_up(verb),
            Input::Undo { delete_data } => self.undo(delete_data),
            Input::UndoEnded(undone) => {
                self.state.busy = false;
                self.access.busy = false;
                self.poll();
                self.publish();
                if undone.data == Data::Deleted {
                    // why: reading the store would make its directory again
                    self.preset = None;
                    self.keyboard_stale = true;
                } else {
                    self.read_preset();
                }
                self.publish_keyboard();
                self.read_access();
                (self.emit)(Event::Undone(undone));
            }
            Input::SetupEnded(verb, outcome) => {
                self.access.busy = false;
                self.read_access();
                (self.emit)(Event::SetupEnded { verb, outcome });
            }
            Input::Started(result) => {
                self.state.busy = false;
                let result = result.map(|(activated, link)| {
                    self.remember(&activated.preset);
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
            }
            Input::Stopped(result) => {
                self.state.busy = false;
                self.poll();
                self.publish();
                (self.emit)(Event::Stopped(result));
            }
            Input::Located(number, found) => self.located(number, &found),
            Input::Link(generation, event) => {
                if self.is_current(generation) {
                    self.hear(event);
                }
            }
            Input::UnitChanged(generation) => {
                if self
                    .watch
                    .as_ref()
                    .is_some_and(|w| w.generation == generation)
                {
                    self.poll();
                }
            }
            Input::UnitWatchEnded(generation) => {
                if self
                    .watch
                    .as_ref()
                    .is_some_and(|w| w.generation == generation)
                {
                    self.watch = None;
                }
            }
            Input::LinkEnded(generation) => {
                // the next poll makes a new one if kanata is up
                if self.is_current(generation) {
                    self.drop_link();
                }
            }
        }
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
        let service = self.service();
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
            let unit = service.uninstall().map_err(Arc::new);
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
        // the last poll may be a tick old
        self.poll();
        self.publish();
        let order = if !self.state.quit_leaves_kanata() {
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
        if self.state.busy {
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
        let (port, layout) = (self.port(), self.settings.value().layout);
        self.link_port = port;
        let wanted = self.remembered.value().active_preset.clone();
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
                        let setup = Setup {
                            kanata: path,
                            state_dir,
                            port,
                            layout,
                            wait,
                        };
                        activate(
                            &store,
                            &service,
                            || connect(port),
                            &setup,
                            wanted.as_deref(),
                            &uinput(),
                        )
                    })
                    .map_err(|e| StartError::Activate(Arc::new(e))),
                other => Err(StartError::NoKanata(other)),
            };
            answer.send(Input::Started(result));
        });
    }

    fn stop(&mut self) {
        if self.state.busy {
            return;
        }
        self.state.busy = true;
        self.journal_stale = true;
        self.drop_link();
        let service = self.service();
        let answer = Answer {
            input: self.input.clone(),
            fallback: Some(Input::Stopped(Err(StopError::Interrupted))),
        };
        thread::spawn(move || {
            let result = service.stop().map_err(|e| StopError::Service(Arc::new(e)));
            answer.send(Input::Stopped(result));
        });
    }

    /// Reads the unit's state, and makes or drops the link to match it.
    fn poll(&mut self) {
        self.polled = Instant::now();
        let service = self.service();
        self.state.unit = match service.status() {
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
        self.settle_link();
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
        self.link = Some(LinkHandle {
            generation: self.generation,
            stop: stop.clone(),
        });
        let (generation, input) = (self.generation, self.input.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match link.events().recv_timeout(LINK_POLL) {
                    Ok(event) => {
                        if input.send(Input::Link(generation, event)).is_err() {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        // why: a failed send means the session was dropped, and nobody is left to tell
                        input.send(Input::LinkEnded(generation)).ok();
                        break;
                    }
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
    }

    fn hear(&mut self, event: tcp::Event) {
        match event {
            tcp::Event::Connected { version, .. } => self.state.link = Link::Connected { version },
            tcp::Event::Disconnected => {
                self.state.link = Link::Lost;
                self.state.layer = None;
            }
            tcp::Event::TooOld { version } => {
                self.state.link = Link::Foreign { version };
                self.state.layer = None;
            }
            tcp::Event::LayerChange { name } | tcp::Event::CurrentLayerName { name } => {
                self.state.layer = Some(name);
            }
            _ => {}
        }
    }

    /// Sends kanata's state when it changed since it was last sent.
    fn publish(&mut self) {
        if self.published.as_ref() != Some(&self.state) {
            if self.published.as_ref().map(|p| &p.layer) != Some(&self.state.layer) {
                self.keyboard_stale = true;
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
