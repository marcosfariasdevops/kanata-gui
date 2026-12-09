//! The fakes the session runs on in a test: a user's directories, core's fake systemd and a fake kanata, as one
//! [`World`]. A frontend's scenario tests use it through the `fake` feature.

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kanata_gui_core::apply::RunningConfig;
use kanata_gui_core::conflict::{Process, ProcessLister};
use kanata_gui_core::devices::DeviceSource;
use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kanata::tcp::fake::{Conn, Fake};
use kanata_gui_core::kanata::tcp::{KanataLink, TcpLink, Timing};
use kanata_gui_core::revert::{self, Waits};
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::dbus::BusAddress;
use kanata_gui_core::service::fake::{FakeSystemd, props};
use kanata_gui_core::service::{REVERT_TIMER, Scope, UNIT_NAME, UinputAccess};
use kanata_gui_core::setup::{Outcome, Verb};

use crate::{
    Autostart, AutostartSeam, AutostartState, Dirs, Found, LayoutSource, Notification,
    NotificationId, Notifier, NotifierSeam, NotifyEvent, Parts, ShortcutAction, ShortcutEvent,
    Shortcuts, ShortcutsSeam, ShortcutsState, Tray, TrayEvent, TraySeam,
};
use kanata_gui_core::autostart::{Launch, Start};

fn fast() -> Timing {
    Timing {
        poll: Duration::from_millis(5),
        connect_timeout: Duration::from_millis(500),
        hello_timeout: Duration::from_millis(300),
        backoff_initial: Duration::from_millis(10),
        backoff_max: Duration::from_millis(40),
        stable_after: Duration::from_secs(10),
        reload_grace: Duration::from_millis(100),
    }
}

/// A directory removed when dropped.
pub(crate) struct TempDir(pub(crate) PathBuf);

impl TempDir {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "kanata-gui-fake-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // why: a leftover temp directory is harmless
        fs::remove_dir_all(&self.0).ok();
    }
}

/// One user's directories, a fake systemd over them, a fake kanata binary whose `--check` passes (but for an option
/// named `no-such-option`, #48), and a fake
/// kanata TCP server running `script` on each connection.
pub struct World {
    dir: TempDir,
    pub systemd: Arc<FakeSystemd>,
    pub tcp: Fake,
    /// The layout the session reads; none until a test sets one.
    pub layout: Arc<FakeLayout>,
    /// The keyboard access and the setup helper; ready until a test says otherwise.
    pub access: Arc<FakeAccess>,
    /// The running processes; none until a test adds one.
    pub processes: Arc<FakeProcesses>,
    /// The machine's keyboards; two until a test sets others.
    pub keyboards: Arc<FakeKeyboards>,
    /// The config the fake kanata process was started with; unknown until a test sets one.
    pub running_config: Arc<Mutex<RunningConfig>>,
    /// What the search for kanata finds; a usable kanata until a test says otherwise.
    pub kanata: Arc<FakeKanata>,
    /// The tray: no host on this desktop (closing the window quits) until a test says otherwise.
    pub tray: Arc<FakeTray>,
    /// Starting the app at login: off, and answering at once, until a test says otherwise.
    pub autostart: Arc<FakeAutostart>,
    /// The global shortcuts: registered at once, none assigned, until a test says otherwise.
    pub shortcuts: Arc<FakeShortcuts>,
    /// The notification server: it shows what the session sends and numbers it, until a test says otherwise.
    pub notifier: Arc<FakeNotifier>,
}

/// A notification server a test looks at: it records what the session sent and closed, hands out ids and, as a real
/// server does, gives a notification that replaces one the id of the one it replaced.
pub struct FakeNotifier {
    sent: Mutex<Vec<Notification>>,
    closed: Mutex<Vec<NotificationId>>,
    next: AtomicU32,
    attempts: AtomicU32,
    shown: AtomicBool,
    events: Mutex<Option<Sender<NotifyEvent>>>,
}

impl Default for FakeNotifier {
    fn default() -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            closed: Mutex::new(Vec::new()),
            next: AtomicU32::new(1),
            attempts: AtomicU32::new(0),
            shown: AtomicBool::new(true),
            events: Mutex::new(None),
        }
    }
}

impl FakeNotifier {
    /// Every notification the session sent, in order.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn sent(&self) -> Vec<Notification> {
        self.sent.lock().unwrap().clone()
    }

    /// How many times the session tried to show a notification, whether or not the server showed it.
    #[must_use]
    pub fn attempts(&self) -> u32 {
        self.attempts.load(Ordering::Relaxed)
    }

    /// Every notification the session closed, in order.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn closed(&self) -> Vec<NotificationId> {
        self.closed.lock().unwrap().clone()
    }

    /// Whether the desktop has a server that shows notifications; with none, the session's call gets `None`.
    pub fn set_shown(&self, shown: bool) {
        self.shown.store(shown, Ordering::Relaxed);
    }

    /// The user does `event` with a notification. An event from a foreign sender is the real seam's to refuse, and a
    /// test of it sends one on a private bus.
    ///
    /// # Panics
    /// When no session was started on these parts yet.
    pub fn raise(&self, event: NotifyEvent) {
        self.events
            .lock()
            .unwrap()
            .as_ref()
            .expect("a session was started on these parts")
            .send(event)
            .expect("the session is running");
    }

    /// The seam of a session: its events come on a new channel.
    fn seam(self: &Arc<Self>) -> NotifierSeam {
        let (sender, events) = channel();
        *self.events.lock().unwrap() = Some(sender);
        NotifierSeam {
            notifier: self.clone(),
            events,
        }
    }
}

impl Notifier for FakeNotifier {
    fn notify(&self, notification: &Notification) -> Option<NotificationId> {
        self.attempts.fetch_add(1, Ordering::Relaxed);
        if !self.shown.load(Ordering::Relaxed) {
            return None;
        }
        self.sent.lock().unwrap().push(notification.clone());
        Some(
            notification
                .replaces
                .unwrap_or_else(|| NotificationId(self.next.fetch_add(1, Ordering::Relaxed))),
        )
    }

    fn close(&self, id: NotificationId) {
        self.closed.lock().unwrap().push(id);
    }
}

/// The desktop's start at login, as a test sets it: it records each call with the command it was given, and can hold the
/// answer back as the portal's dialog does.
pub struct FakeAutostart {
    state: Mutex<AutostartState>,
    calls: Mutex<Vec<(bool, Launch)>>,
    /// When set, a call leaves the state pending until [`FakeAutostart::answer`].
    hold: AtomicBool,
    events: Mutex<Option<Sender<AutostartState>>>,
}

impl Default for FakeAutostart {
    fn default() -> Self {
        Self {
            state: Mutex::new(AutostartState::Disabled),
            calls: Mutex::new(Vec::new()),
            hold: AtomicBool::new(false),
            events: Mutex::new(None),
        }
    }
}

impl FakeAutostart {
    /// Every call of `set`: what it asked for and the command it gave.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn calls(&self) -> Vec<(bool, Launch)> {
        self.calls.lock().unwrap().clone()
    }

    /// The desktop already has the start at login in `state`.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn preset(&self, state: AutostartState) {
        *self.state.lock().unwrap() = state;
    }

    /// From now on a call waits for the user's answer ([`FakeAutostart::answer`]) instead of finishing at once.
    pub fn hold_answers(&self) {
        self.hold.store(true, Ordering::Relaxed);
    }

    /// The user answers the dialog: the state is `state`, and the session is told.
    ///
    /// # Panics
    /// When no session was started on these parts yet.
    pub fn answer(&self, state: AutostartState) {
        *self.state.lock().unwrap() = state.clone();
        self.events
            .lock()
            .unwrap()
            .as_ref()
            .expect("a session was started on these parts")
            .send(state)
            .expect("the session is running");
    }

    /// The seam of a session: its answers come on a new channel.
    fn seam(self: &Arc<Self>) -> AutostartSeam {
        let (sender, events) = channel();
        *self.events.lock().unwrap() = Some(sender);
        AutostartSeam {
            autostart: self.clone(),
            events,
        }
    }
}

impl Autostart for FakeAutostart {
    fn state(&self) -> AutostartState {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, enabled: bool, launch: &Launch) {
        self.calls.lock().unwrap().push((enabled, launch.clone()));
        *self.state.lock().unwrap() = if self.hold.load(Ordering::Relaxed) {
            AutostartState::Pending
        } else if enabled {
            AutostartState::Enabled
        } else {
            AutostartState::Disabled
        };
    }
}

/// The desktop's global shortcuts, as a test sets them: it records each registration and lets a test press a shortcut or
/// change what the user assigned.
pub struct FakeShortcuts {
    state: Mutex<ShortcutsState>,
    calls: Mutex<Vec<Vec<ShortcutAction>>>,
    events: Mutex<Option<Sender<ShortcutEvent>>>,
}

impl Default for FakeShortcuts {
    fn default() -> Self {
        Self {
            state: Mutex::new(Self::unassigned()),
            calls: Mutex::new(Vec::new()),
            events: Mutex::new(None),
        }
    }
}

impl FakeShortcuts {
    /// Every action registered and none assigned.
    fn unassigned() -> ShortcutsState {
        ShortcutsState::Bound(
            ShortcutAction::ALL
                .into_iter()
                .map(|action| (action, String::new()))
                .collect(),
        )
    }

    /// The actions of each call of `bind`.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn calls(&self) -> Vec<Vec<ShortcutAction>> {
        self.calls.lock().unwrap().clone()
    }

    /// The desktop already has the shortcuts in `state`, which the next call of `bind` keeps.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn preset(&self, state: ShortcutsState) {
        *self.state.lock().unwrap() = state;
    }

    /// The desktop's state changes to `state`, and the session is told.
    ///
    /// # Panics
    /// When no session was started on these parts yet.
    pub fn change(&self, state: ShortcutsState) {
        *self.state.lock().unwrap() = state.clone();
        self.send(ShortcutEvent::Changed(state));
    }

    /// The user presses the shortcut of `action`.
    ///
    /// # Panics
    /// When no session was started on these parts yet.
    pub fn press(&self, action: ShortcutAction) {
        self.send(ShortcutEvent::Activated(action));
    }

    fn send(&self, event: ShortcutEvent) {
        self.events
            .lock()
            .unwrap()
            .as_ref()
            .expect("a session was started on these parts")
            .send(event)
            .expect("the session is running");
    }

    /// The seam of a session: its events come on a new channel.
    fn seam(self: &Arc<Self>) -> ShortcutsSeam {
        let (sender, events) = channel();
        *self.events.lock().unwrap() = Some(sender);
        ShortcutsSeam {
            shortcuts: self.clone(),
            events,
        }
    }
}

impl Shortcuts for FakeShortcuts {
    fn state(&self) -> ShortcutsState {
        self.state.lock().unwrap().clone()
    }

    fn bind(&self, actions: &[ShortcutAction]) {
        self.calls.lock().unwrap().push(actions.to_vec());
    }
}

/// A tray a test looks at and clicks: it records what the session showed and raises the events a user would.
pub struct FakeTray {
    shown: Mutex<Vec<kanata_gui_core::tray::State>>,
    hidden: AtomicU32,
    available: AtomicBool,
    events: Mutex<Option<Sender<TrayEvent>>>,
}

impl Default for FakeTray {
    fn default() -> Self {
        Self {
            shown: Mutex::new(Vec::new()),
            hidden: AtomicU32::new(0),
            available: AtomicBool::new(false),
            events: Mutex::new(None),
        }
    }
}

impl FakeTray {
    /// Every state the session showed, in order.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn shown(&self) -> Vec<kanata_gui_core::tray::State> {
        self.shown.lock().unwrap().clone()
    }

    /// The state the session showed last.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn last(&self) -> Option<kanata_gui_core::tray::State> {
        self.shown.lock().unwrap().last().cloned()
    }

    /// How many times the session took the item off the panel.
    #[must_use]
    pub fn hidden(&self) -> u32 {
        self.hidden.load(Ordering::Relaxed)
    }

    /// Whether the item can be seen, as the desktop would say.
    pub fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::Relaxed);
    }

    /// The user does `event` on the item. A click on a foreign sender is the real seam's to refuse, and a test of it
    /// sends one on a private bus.
    ///
    /// # Panics
    /// When no session was started on these parts yet.
    pub fn click(&self, event: TrayEvent) {
        self.events
            .lock()
            .unwrap()
            .as_ref()
            .expect("a session was started on these parts")
            .send(event)
            .expect("the session is running");
    }

    /// The seam of a session: its events come on a new channel.
    fn seam(self: &Arc<Self>) -> TraySeam {
        let (sender, events) = channel();
        *self.events.lock().unwrap() = Some(sender);
        TraySeam {
            tray: self.clone(),
            events,
        }
    }
}

impl Tray for FakeTray {
    fn available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }

    fn show(&self, state: &kanata_gui_core::tray::State) {
        self.shown.lock().unwrap().push(state.clone());
    }

    fn hide(&self) {
        self.hidden.fetch_add(1, Ordering::Relaxed);
    }
}

/// The process table, as a test sets it.
#[derive(Default)]
pub struct FakeProcesses(Mutex<Vec<Process>>);

impl FakeProcesses {
    /// The processes running from now on.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn set(&self, processes: Vec<Process>) {
        *self.0.lock().unwrap() = processes;
    }
}

impl ProcessLister for FakeProcesses {
    fn processes(&self) -> std::io::Result<Vec<Process>> {
        Ok(self.0.lock().unwrap().clone())
    }
}

/// The keyboards of the machine, as a test sets them: a list, or a failure to read it.
pub struct FakeKeyboards(Mutex<Option<Vec<String>>>);

impl Default for FakeKeyboards {
    fn default() -> Self {
        Self(Mutex::new(Some(vec![
            "AT Translated Set 2 keyboard".to_owned(),
            "Keychron K2".to_owned(),
        ])))
    }
}

impl FakeKeyboards {
    /// The keyboards from now on; `None` is a list that cannot be read.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn set(&self, keyboards: Option<Vec<String>>) {
        *self.0.lock().unwrap() = keyboards;
    }
}

impl DeviceSource for FakeKeyboards {
    fn keyboards(&self) -> std::io::Result<Vec<String>> {
        self.0
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| std::io::Error::other("the fake list cannot be read"))
    }
}

/// The search for kanata: what it finds with no binary chosen in the settings, and with one.
pub struct FakeKanata {
    bundled: Mutex<Option<Located>>,
    chosen: Mutex<Option<Located>>,
}

impl FakeKanata {
    /// What the search finds with no binary chosen; `None` is the world's usable kanata.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn set_bundled(&self, located: Option<Located>) {
        *self.bundled.lock().unwrap() = located;
    }

    /// What the search finds when the settings name a binary; `None` is the world's usable kanata.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn set_chosen(&self, located: Option<Located>) {
        *self.chosen.lock().unwrap() = located;
    }

    fn find(&self, chosen: bool, usable: &Path) -> Located {
        let set = if chosen { &self.chosen } else { &self.bundled };
        set.lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Located::Found {
                path: usable.to_owned(),
                version: "1.12.0".parse().unwrap(),
                tcp_server: true,
                bundled_problem: None,
            })
    }
}

/// The groups as the session sees them, and a setup helper that changes them as the real one would: an add puts a user
/// who is not a member in the database (this session then needs a new login), a remove takes them out again.
pub struct FakeAccess {
    uinput: Mutex<UinputAccess>,
    answer: Mutex<Option<Outcome>>,
    runs: Mutex<Vec<Verb>>,
}

impl Default for FakeAccess {
    fn default() -> Self {
        Self {
            uinput: Mutex::new(UinputAccess::Ready),
            answer: Mutex::new(None),
            runs: Mutex::new(Vec::new()),
        }
    }
}

impl FakeAccess {
    /// What the groups and the session say from now on.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn set(&self, uinput: UinputAccess) {
        *self.uinput.lock().unwrap() = uinput;
    }

    /// The next runs end with `outcome` and change nothing, as a dismissed prompt or a failure does; `None` goes back
    /// to a helper that does its work.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn answer(&self, outcome: Option<Outcome>) {
        *self.answer.lock().unwrap() = outcome;
    }

    /// The verbs the helper was run with, in order.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    #[must_use]
    pub fn runs(&self) -> Vec<Verb> {
        self.runs.lock().unwrap().clone()
    }

    fn uinput(&self) -> UinputAccess {
        self.uinput.lock().unwrap().clone()
    }

    fn run(&self, verb: Verb) -> Outcome {
        self.runs.lock().unwrap().push(verb);
        if let Some(outcome) = self.answer.lock().unwrap().clone() {
            return outcome;
        }
        let mut uinput = self.uinput.lock().unwrap();
        // this session's groups stay as they were until the next login
        *uinput = match (verb, uinput.clone()) {
            (Verb::Add, UinputAccess::NotMember) => UinputAccess::NeedsRelogin {
                group: "uinput".to_owned(),
            },
            (Verb::Remove, UinputAccess::NeedsRelogin { .. }) => UinputAccess::NotMember,
            (_, same) => same,
        };
        Outcome::Done(verb)
    }
}

/// A layout source a test sets by hand.
#[derive(Default)]
pub struct FakeLayout(Mutex<Option<Found>>);

impl FakeLayout {
    /// The desktop's active layout becomes `found`; `None` is no source on the bus.
    ///
    /// # Panics
    /// When another thread panicked holding the lock.
    pub fn set(&self, found: Option<Found>) {
        *self.0.lock().unwrap() = found;
    }
}

impl LayoutSource for FakeLayout {
    fn active(&self) -> Option<Found> {
        self.0.lock().unwrap().clone()
    }
}

impl World {
    /// # Panics
    /// When the directories or the fake binary cannot be written.
    #[must_use]
    pub fn new(script: impl Fn(&mut Conn) + Send + 'static) -> Self {
        let dir = TempDir::new();
        let units = dir.0.join(".config/systemd/user");
        fs::create_dir_all(&units).unwrap();
        let kanata = dir.0.join("kanata");
        // `--check` passes, except for a config that sets `defcfg` option `no-such-option`, which kanata refuses
        fs::write(
            &kanata,
            "#!/bin/sh\nfor a in \"$@\"; do\n  if [ -f \"$a\" ] && grep -q '^  no-such-option ' \"$a\"; then\n    echo 'Error: unknown defcfg option: no-such-option'\n    exit 1\n  fi\ndone\nexit 0\n",
        )
        .unwrap();
        fs::set_permissions(&kanata, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            systemd: Arc::new(FakeSystemd::with_unit_dir(&units)),
            dir,
            tcp: Fake::start(script),
            layout: Arc::new(FakeLayout::default()),
            access: Arc::new(FakeAccess::default()),
            processes: Arc::new(FakeProcesses::default()),
            keyboards: Arc::new(FakeKeyboards::default()),
            running_config: Arc::new(Mutex::new(RunningConfig::Unknown)),
            kanata: Arc::new(FakeKanata {
                bundled: Mutex::new(None),
                chosen: Mutex::new(None),
            }),
            tray: Arc::new(FakeTray::default()),
            autostart: Arc::new(FakeAutostart::default()),
            shortcuts: Arc::new(FakeShortcuts::default()),
            notifier: Arc::new(FakeNotifier::default()),
        }
    }

    /// kanata already runs, as after an earlier run of the app.
    #[must_use]
    pub fn running(self) -> Self {
        self.systemd.add(
            Scope::User,
            UNIT_NAME,
            props("active", "running", "success", 42, "disabled", ""),
        );
        self
    }

    /// The revert timer fires and the user manager runs `kanata-gui-ctl revert`, which no session needs to be alive
    /// for; whether a timer waited.
    ///
    /// # Panics
    /// When the revert fails.
    #[must_use]
    pub fn fire_revert(&self) -> bool {
        if self.systemd.fire(REVERT_TIMER).is_none() {
            return false;
        }
        let addr = self.tcp.addr;
        revert::revert(
            &self.dirs().state,
            &*self.systemd,
            |_port| TcpLink::connect(addr, fast()),
            &Waits::default(),
        )
        .expect("the revert of a fake world works");
        true
    }

    /// The directories the session on this world uses.
    #[must_use]
    pub fn dirs(&self) -> Dirs {
        Dirs::xdg(Path::new(&self.dir.0), None, None)
    }

    /// The parts for a session on this world.
    ///
    /// # Panics
    /// When the constant kanata version does not parse.
    #[must_use]
    pub fn parts(&self) -> Parts<Arc<FakeSystemd>> {
        let addr = self.tcp.addr;
        let kanata = self.dir.0.join("kanata");
        Parts {
            systemd: self.systemd.clone(),
            sandbox: Sandbox::None,
            // the port the unit gets is one nothing listens on, so the activation's port probe passes; the link goes
            // to the fake
            connect: Arc::new(move |_port| -> Box<dyn KanataLink + Send> {
                Box::new(TcpLink::connect(addr, fast()))
            }),
            kanata: {
                let fake = self.kanata.clone();
                Arc::new(move |chosen| fake.find(chosen.is_some(), &kanata))
            },
            uinput: {
                let access = self.access.clone();
                Arc::new(move || access.uinput())
            },
            setup: {
                let access = self.access.clone();
                Arc::new(move |verb| access.run(verb))
            },
            processes: self.processes.clone(),
            keyboards: self.keyboards.clone(),
            running_config: {
                let config = self.running_config.clone();
                Arc::new(move |_pid| config.lock().unwrap().clone())
            },
            uid: 1000,
            dirs: self.dirs(),
            home: self.dir.0.clone(),
            layout: self.layout.clone(),
            default_port: Fake::unused_addr().port(),
            tick: Duration::from_millis(10),
            // the unit is followed by its watch; the fake announces every change it makes
            safety: Duration::from_secs(60),
            wait: Duration::from_secs(3),
            ctl: self.dir.0.join("kanata-gui-ctl"),
            monotonic: {
                let systemd = self.systemd.clone();
                Arc::new(move || systemd.monotonic())
            },
            journal_lines: 10,
            // short, so a test sees the burst end without waiting for a real session's half minute
            calm: Duration::from_millis(200),
            retry: Duration::from_millis(50),
            tray: Some(self.tray.seam()),
            autostart: Some(self.autostart.seam()),
            shortcuts: Some(self.shortcuts.seam()),
            notifier: Some(self.notifier.seam()),
            launch: Launch {
                program: "kanata-gui-fake".to_owned(),
            },
            start: Start::default(),
        }
    }
}

/// A `dbus-daemon` of its own, killed with the value: a private session bus for the tests of what talks D-Bus. Needs
/// `dbus-daemon`, which the CI image has.
pub struct PrivateBus {
    daemon: Child,
    /// The bus's address, as `DBUS_SESSION_BUS_ADDRESS` says it.
    pub address: String,
}

impl PrivateBus {
    /// Starts the daemon and waits for its address.
    ///
    /// # Panics
    /// When `dbus-daemon` does not start.
    #[must_use]
    pub fn start() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is in the CI image");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().expect("piped"))
            .read_line(&mut address)
            .expect("the daemon prints its address");
        Self {
            daemon,
            address: address.trim().to_owned(),
        }
    }

    /// The bus as the session's seams take it.
    #[must_use]
    pub fn bus(&self) -> BusAddress {
        BusAddress::Address(self.address.clone())
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        // why: the daemon may be gone already, and nothing is left to do about it
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// A kanata that accepts a connection, greets it, answers a reload as done and a layer request with the first layer, and
/// holds the connection open.
pub fn hold(conn: &mut Conn) {
    conn.handshake();
    while let Some(line) = conn.recv() {
        if line.contains("Reload") {
            conn.send("status_ok");
            conn.send("reload_result_ok");
        } else if line.contains("RequestCurrentLayerName") {
            conn.send_raw("{\"CurrentLayerName\":{\"name\":\"base\"}}\n");
        } else if line.contains("RequestCurrentLayerInfo") {
            conn.send_raw(
                "{\"CurrentLayerInfo\":{\"name\":\"base\",\"cfg_text\":\"(deflayer base\\n  a\\n)\"}}\n",
            );
        }
    }
}
