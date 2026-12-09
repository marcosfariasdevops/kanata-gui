//! The session against core's fake systemd and fake kanata, on a UI thread that is the test's own.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kanata_gui_core::kanata::locate::Located;
use kanata_gui_core::kanata::tcp::fake::{Conn, Fake};
use kanata_gui_core::kanata::tcp::{KanataLink, TcpLink, Timing};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::service::fake::{FakeSystemd, props};
use kanata_gui_core::service::{Scope, ServiceError, UNIT_NAME, UinputAccess};

use crate::{
    Dirs, Event, Job, KanataState, Link, Offer, Order, Parts, QuitNote, Session, StartError, Unit,
};

const WAIT: Duration = Duration::from_secs(5);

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
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "kanata-gui-session-{}-{}",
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

/// One user's directories, a fake systemd over them, a fake kanata binary whose `--check` passes, and a fake
/// kanata TCP server running `script` on each connection.
struct World {
    dir: TempDir,
    systemd: Arc<FakeSystemd>,
    tcp: Fake,
}

impl World {
    fn new(script: impl Fn(&mut Conn) + Send + 'static) -> Self {
        let dir = TempDir::new();
        let units = dir.0.join(".config/systemd/user");
        fs::create_dir_all(&units).unwrap();
        let kanata = dir.0.join("kanata");
        fs::write(&kanata, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&kanata, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            systemd: Arc::new(FakeSystemd::with_unit_dir(&units)),
            dir,
            tcp: Fake::start(script),
        }
    }

    /// kanata already runs, as after an earlier run of the app.
    fn running(self) -> Self {
        self.systemd.add(
            Scope::User,
            UNIT_NAME,
            props("active", "running", "success", 42, "disabled", ""),
        );
        self
    }

    fn parts(&self) -> Parts<Arc<FakeSystemd>> {
        let addr = self.tcp.addr;
        let kanata = self.dir.0.join("kanata");
        Parts {
            systemd: self.systemd.clone(),
            // the port the unit gets is one nothing listens on, so the activation's port probe passes; the link goes
            // to the fake
            connect: Arc::new(move |_port| -> Box<dyn KanataLink + Send> {
                Box::new(TcpLink::connect(addr, fast()))
            }),
            kanata: Arc::new(move || Located::Found {
                path: kanata.clone(),
                version: "1.12.0".parse().unwrap(),
                tcp_server: true,
            }),
            uinput: Arc::new(|| UinputAccess::Ready),
            dirs: Dirs::xdg(Path::new(&self.dir.0), None, None),
            port: Fake::unused_addr().port(),
            layout: LayoutId::Ansi,
            tick: Duration::from_millis(10),
            wait: Duration::from_secs(3),
            journal_lines: 10,
        }
    }

    fn start(&self) -> Ui {
        Ui::start(self.parts())
    }
}

/// The test's thread as the frontend's UI thread.
struct Ui {
    session: Session,
    jobs: Receiver<Job>,
    events: Receiver<Event>,
    seen: Vec<Event>,
    /// Where [`Ui::until`] looks next in `seen`.
    next: usize,
}

impl Ui {
    fn start(parts: Parts<Arc<FakeSystemd>>) -> Self {
        let (jobs_in, jobs) = channel::<Job>();
        let (events_in, events) = channel();
        let session = Session::start(
            parts,
            move |job| {
                jobs_in.send(job).ok();
            },
            move |event| {
                events_in.send(event).ok();
            },
        );
        Self {
            session,
            jobs,
            events,
            seen: Vec::new(),
            next: 0,
        }
    }

    /// The next event `wanted` takes, after the one the last call found, running the UI thread until it arrives;
    /// panics after [`WAIT`].
    fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
        let end = Instant::now() + WAIT;
        loop {
            while self.next < self.seen.len() {
                self.next += 1;
                if let Some(found) = wanted(&self.seen[self.next - 1]) {
                    return found;
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            let Ok(job) = self.jobs.recv_timeout(left) else {
                panic!("no {what} within {WAIT:?}; seen: {:#?}", self.seen)
            };
            job();
            self.seen.extend(self.events.try_iter());
        }
    }

    /// Waits for a state `wanted` accepts.
    fn state(&mut self, what: &str, wanted: impl Fn(&KanataState) -> bool) -> KanataState {
        self.until(what, |e| match e {
            Event::Kanata(s) if wanted(s) => Some(s.clone()),
            _ => None,
        })
    }

    fn order(&mut self) -> Order {
        self.until("an order", |e| match e {
            Event::Window(o) => Some(o.clone()),
            _ => None,
        })
    }
}

fn hold(conn: &mut Conn) {
    conn.handshake();
    conn.hold();
}

#[test]
fn it_shows_the_window_and_the_state_at_the_start() {
    let world = World::new(hold);
    let mut ui = world.start();
    let first = ui.state("the first state", |_| true);
    assert_eq!(
        first,
        KanataState {
            unit: Unit::NotInstalled,
            link: Link::Off,
            layer: None,
            busy: false
        }
    );
    assert_eq!(ui.order(), Order::Show);
}

#[test]
fn start_runs_kanata_and_follows_its_layer_then_stop_stops_it() {
    let world = World::new(hold);
    let mut ui = world.start();
    ui.state("the first state", |_| true);
    ui.session.start_kanata();
    ui.state("busy", |s| s.busy);
    // the state comes first, so a frontend that shows the outcome already shows the state it left
    ui.state("running and connected", |s| {
        !s.busy
            && s.unit == Unit::Running
            && matches!(s.link, Link::Connected { .. })
            && s.layer.as_deref() == Some("base")
    });
    let started = ui.until("the start's outcome", |e| match e {
        Event::Started(r) => Some(r.clone()),
        _ => None,
    });
    let activated = started.expect("kanata starts");
    assert_eq!(activated.layer, "base");

    ui.session.stop_kanata();
    ui.state("stopped", |s| {
        !s.busy && s.unit == Unit::Stopped && s.link == Link::Off && s.layer.is_none()
    });
    let stopped = ui.until("the stop's outcome", |e| match e {
        Event::Stopped(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(stopped);
}

#[test]
fn a_unit_that_fails_is_reported_with_its_journal() {
    let world = World::new(hold);
    world.systemd.set_crashing(true);
    world.systemd.set_journal(&["kanata[1]: error in config"]);
    let mut ui = world.start();
    ui.session.start_kanata();
    ui.state("waiting to be restarted", |s| {
        !s.busy && s.unit == Unit::Starting
    });
    let error = ui.until("the start's outcome", |e| match e {
        Event::Started(r) => Some(r.clone()),
        _ => None,
    });
    let Err(StartError::Activate(error)) = error else {
        panic!("{error:?}")
    };
    assert!(matches!(
        &*error,
        kanata_gui_core::activate::Error::Service(ServiceError::StartFailed { .. })
    ));
    // systemd retries until the start limit
    for _ in 0..4 {
        world.systemd.advance();
    }
    let failed = ui.state("failed", |s| matches!(s.unit, Unit::Failed { .. }));
    assert_eq!(
        failed.unit,
        Unit::Failed {
            reason: "kanata failed repeatedly and systemd stopped restarting it".into(),
            start_limit_hit: true,
            journal: vec!["kanata[1]: error in config".into()],
        }
    );
    assert_eq!(failed.link, Link::Off);
}

#[test]
fn a_lost_link_is_reported_and_comes_back() {
    let world = World::new(|conn| {
        conn.handshake();
        if conn.index > 0 {
            conn.hold();
        }
    })
    .running();
    let mut ui = world.start();
    ui.state("connected", |s| matches!(s.link, Link::Connected { .. }));
    ui.state("lost", |s| s.link == Link::Lost && s.layer.is_none());
    let back = ui.state("connected again", |s| {
        matches!(s.link, Link::Connected { .. }) && s.layer.is_some()
    });
    assert_eq!(back.unit, Unit::Running);
}

#[test]
fn quit_asks_first_while_kanata_runs_and_leaves_it_running() {
    let world = World::new(hold).running();
    let mut ui = world.start();
    ui.state("running", |s| s.unit == Unit::Running);
    assert_eq!(ui.order(), Order::Show);
    ui.session.window_closed();
    assert_eq!(ui.order(), Order::ConfirmQuit(QuitNote::KanataKeepsRunning));
    ui.session.quit_confirmed();
    assert_eq!(ui.order(), Order::Quit { code: 0 });
    drop(ui);
    assert!(
        !world.systemd.calls().iter().any(|c| c.contains("stop")),
        "{:?}",
        world.systemd.calls()
    );
}

#[test]
fn quit_does_not_ask_when_kanata_does_not_run() {
    let world = World::new(hold);
    let mut ui = world.start();
    ui.state("not installed", |s| s.unit == Unit::NotInstalled);
    assert_eq!(ui.order(), Order::Show);
    ui.session.quit_chosen();
    assert_eq!(ui.order(), Order::Quit { code: 0 });
}

#[test]
fn quit_during_a_start_asks_first() {
    // the fake never answers, so the start stays busy until it gives up
    let world = World::new(|conn| {
        conn.hold();
    });
    let mut ui = world.start();
    ui.state("not installed", |s| s.unit == Unit::NotInstalled);
    ui.session.start_kanata();
    ui.state("busy", |s| s.busy);
    ui.session.quit_chosen();
    let order = ui.until("an order to ask", |e| match e {
        Event::Window(o @ Order::ConfirmQuit(_)) => Some(o.clone()),
        _ => None,
    });
    assert_eq!(order, Order::ConfirmQuit(QuitNote::KanataMayKeepRunning));
}

#[test]
fn the_offer_follows_the_state() {
    let state = |unit, busy| KanataState {
        unit,
        link: Link::Off,
        layer: None,
        busy,
    };
    let offer = |start, restarts, stop| Offer {
        start,
        restarts,
        stop,
    };
    assert_eq!(
        state(Unit::Stopped, false).offer(),
        offer(true, false, false)
    );
    assert_eq!(
        state(Unit::NotInstalled, false).offer(),
        offer(true, false, false)
    );
    assert_eq!(state(Unit::Running, false).offer(), offer(true, true, true));
    assert_eq!(
        state(Unit::Starting, false).offer(),
        offer(true, true, true)
    );
    assert_eq!(
        state(Unit::Running, true).offer(),
        offer(false, true, false)
    );
}
