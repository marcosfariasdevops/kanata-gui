//! The session against core's fake systemd and fake kanata, on a UI thread that is the test's own.

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kanata_gui_core::apply::RunningConfig;
use kanata_gui_core::instance::InstanceId;
use kanata_gui_core::kanata::tcp::fake::Conn;
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Layer, LayerId, Preset};
use kanata_gui_core::revert::{self, Class};
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::fake::FakeSystemd;
use kanata_gui_core::service::{FailReason, ServiceError};
use kanata_gui_core::store::{Loaded, Store};

use crate::fake::{FakeLayout, World, hold};
use crate::{
    Access, Chain, Data, Event, Found, Job, KanataState, KeyboardView, LayoutSource, Link, Offer,
    Order, Parts, QuitNote, Session, Settings, SetupOutcome, Source, StartError, UinputAccess,
    UinputSetup, Undone, Unit, Verb, WindowState,
};
use kanata_gui_core::text::Message;
use kanata_gui_core::xkb::Names;

const WAIT: Duration = Duration::from_secs(5);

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

#[test]
fn it_shows_the_window_and_the_state_at_the_start() {
    let world = World::new(hold);
    let mut ui = Ui::start(world.parts());
    let first = ui.state("the first state", |_| true);
    assert_eq!(
        first,
        KanataState {
            unit: Unit::NotInstalled,
            link: Link::Off,
            layer: None,
            busy: false,
            shown: InstanceId::Default,
        }
    );
    assert_eq!(ui.order(), Order::Show);
}

impl Ui {
    fn layout(&mut self) -> crate::Layout {
        self.until("a layout", |e| match e {
            Event::Layout(l) => Some((**l).clone()),
            _ => None,
        })
    }
}

fn found(source: Source, layout: &str, variant: &str) -> Found {
    Found {
        source,
        names: Names::new(layout, variant),
    }
}

#[test]
fn with_no_source_the_fallback_layout_is_used_and_reported() {
    let world = World::new(hold);
    let mut ui = Ui::start(world.parts());
    let layout = ui.layout();
    assert_eq!(layout.source, Source::Fallback);
    assert_eq!(layout.names, Names::fallback());
    assert_eq!(layout.labels.label(16), Some("Q"));
}

#[test]
fn a_layout_switch_is_published_once_with_the_new_labels() {
    let world = World::new(hold);
    world.layout.set(Some(found(Source::Kde, "br", "abnt2")));
    let mut ui = Ui::start(world.parts());
    let first = ui.layout();
    assert_eq!(first.source, Source::Kde);
    assert_eq!(first.labels.label(89), Some("/"));

    world.layout.set(Some(found(Source::Kde, "de", "")));
    let second = ui.layout();
    assert_eq!(second.names, Names::new("de", ""));
    assert_eq!(second.labels.label(21), Some("Z"));

    // the source going away is the fallback again
    world.layout.set(None);
    assert_eq!(ui.layout().source, Source::Fallback);
}

#[test]
fn a_layout_that_does_not_compile_falls_back_and_says_so() {
    let world = World::new(hold);
    world
        .layout
        .set(Some(found(Source::Gnome, "nonexistent-layout", "")));
    let mut ui = Ui::start(world.parts());
    let layout = ui.layout();
    assert_eq!(layout.source, Source::Fallback);
    assert_eq!(layout.names, Names::fallback());
}

#[test]
fn the_first_source_of_a_chain_that_answers_wins() {
    let kde = FakeLayout::default();
    let locale = FakeLayout::default();
    locale.set(Some(found(Source::SystemDefault, "fr", "")));
    let chain = Chain(vec![Box::new(kde), Box::new(locale)]);
    assert_eq!(chain.active().unwrap().source, Source::SystemDefault);
}

#[test]
fn a_start_runs_the_remembered_preset_and_remembers_the_one_it_ran() {
    let world = World::new(hold);
    let dirs = world.dirs();
    let store = Store::open(&dirs.config).unwrap();
    for name in ["default", "work"] {
        store.save(name, &Preset::new(LayoutId::Ansi)).unwrap();
    }
    fs::create_dir_all(&dirs.state).unwrap();
    let file = dirs.state.join("state.toml");
    fs::write(&file, "version = 1\nactive_preset = \"work\"\n").unwrap();

    let mut ui = Ui::start(world.parts());
    ui.session.start_kanata();
    let started = ui.until("the start's outcome", |e| match e {
        Event::Started(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(started.expect("kanata starts").preset, "work");

    // a preset that is gone falls back, and the one that ran is what is kept
    fs::remove_file(dirs.config.join("presets/work.json")).unwrap();
    ui.session.start_kanata();
    let started = ui.until("the second outcome", |e| match e {
        Event::Started(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(started.expect("kanata restarts").preset, "default");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "version = 1\nactive_preset = \"default\"\nkept = [\"default\"]\n"
    );
}

/// The `kept` line of the remembered state, once it reads `wanted`.
fn kept_becomes(dirs: &crate::Dirs, wanted: &str) {
    let file = dirs.state.join("state.toml");
    let end = Instant::now() + WAIT;
    loop {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let kept = text.lines().find(|l| l.starts_with("kept")).unwrap_or("");
        if kept == wanted {
            return;
        }
        assert!(Instant::now() < end, "kept is {kept:?}, not {wanted:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn kept_world(names: &[&str], kept: &str) -> World {
    let world = World::new(hold);
    let dirs = world.dirs();
    let store = Store::open(&dirs.config).unwrap();
    for name in names {
        store.save(name, &Preset::new(LayoutId::Ansi)).unwrap();
    }
    fs::create_dir_all(&dirs.state).unwrap();
    fs::write(
        dirs.state.join("state.toml"),
        format!("version = 1\nactive_preset = \"default\"\nkept = {kept}\n"),
    )
    .unwrap();
    world
}

#[test]
fn the_kept_presets_follow_a_rename_and_lose_a_deleted_one() {
    let world = kept_world(&["default", "work"], "[\"work\", \"default\"]");
    let ui = Ui::start(world.parts());
    ui.session
        .rename_preset("work".to_owned(), "job".to_owned());
    kept_becomes(&world.dirs(), "kept = [\"job\", \"default\"]");
    ui.session.delete_preset("job".to_owned());
    kept_becomes(&world.dirs(), "kept = [\"default\"]");
}

#[test]
fn a_preset_removed_outside_the_app_is_dropped_from_the_kept_ones() {
    let world = kept_world(&["default"], "[\"gone\", \"default\"]");
    let _ui = Ui::start(world.parts());
    kept_becomes(&world.dirs(), "kept = [\"default\"]");
}

#[test]
fn keep_after_a_switch_adds_the_preset_to_the_kept_ones() {
    let world = kept_world(&["default", "work"], "[\"default\"]");
    let mut ui = Ui::start(world.parts());
    ui.session.start_kanata();
    ui.until("the start", |e| {
        matches!(e, Event::Started(Ok(_))).then_some(())
    });
    ui.session.switch_preset("work".to_owned());
    ui.until("the switch", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    ui.until("the countdown", |e| match e {
        Event::Changes(c) if c.offers_keep() => Some(()),
        _ => None,
    });
    // on trial it is not kept yet
    assert_eq!(
        fs::read_to_string(world.dirs().state.join("state.toml"))
            .unwrap()
            .lines()
            .find(|l| l.starts_with("kept")),
        Some("kept = [\"default\"]")
    );
    ui.session.keep_changes();
    kept_becomes(&world.dirs(), "kept = [\"default\", \"work\"]");
}

#[test]
fn a_changed_setting_is_written_once_and_a_repeat_writes_nothing() {
    let world = World::new(hold);
    let file = world.dirs().config.join("settings.toml");
    let mut ui = Ui::start(world.parts());
    let first = ui.until("the settings", |e| match e {
        Event::Settings(s) => Some(s.clone()),
        _ => None,
    });
    assert_eq!(first, Settings::default());
    assert!(!file.exists());

    let changed = Settings {
        port: Some(23_000),
        ..Settings::default()
    };
    ui.session.change_settings(changed.clone());
    ui.until("the change", |e| {
        matches!(e, Event::Settings(s) if *s == changed).then_some(())
    });
    // an equivalent text: a write would replace it
    let sentinel = "# sentinel\nversion = 1\nport = 23000\n";
    fs::write(&file, sentinel).unwrap();
    ui.session.change_settings(changed.clone());
    ui.until("the repeat", |e| {
        matches!(e, Event::Settings(s) if *s == changed).then_some(())
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), sentinel);

    // a refused value is reported and not taken
    ui.session.change_settings(Settings {
        port: Some(0),
        ..changed.clone()
    });
    let problem = ui.until("the refusal", |e| match e {
        Event::SettingsProblem(p) => Some(p.clone()),
        _ => None,
    });
    assert!(matches!(problem, crate::Problem::Invalid { .. }));
    ui.until("the settings after it", |e| {
        matches!(e, Event::Settings(s) if *s == changed).then_some(())
    });
}

#[test]
fn start_runs_kanata_and_follows_its_layer_then_stop_stops_it() {
    let world = World::new(hold);
    let mut ui = Ui::start(world.parts());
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
    let mut ui = Ui::start(world.parts());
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
            reason: FailReason::StartLimit,
            start_limit_hit: true,
            journal: vec!["kanata[1]: error in config".into()],
        }
    );
    assert_eq!(failed.link, Link::Off);
}

#[test]
fn a_change_of_the_unit_is_read_when_systemd_announces_it_not_at_a_tick() {
    let world = World::new(hold).running();
    let mut parts = world.parts();
    // no tick or safety read can see the change in time: only the watch can
    parts.tick = Duration::from_secs(600);
    parts.safety = Duration::from_secs(600);
    let mut ui = Ui::start(parts);
    ui.state("running", |s| s.unit == Unit::Running);
    world
        .systemd
        .emergency_exit(kanata_gui_core::service::UNIT_NAME);
    ui.state("stopped", |s| s.unit == Unit::Stopped);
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
    let mut ui = Ui::start(world.parts());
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
    let mut ui = Ui::start(world.parts());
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
fn the_window_size_is_restored_and_a_maximized_window_keeps_the_size_before() {
    let world = World::new(hold);
    let parts = || {
        let mut parts = world.parts();
        parts.dirs = parts.dirs.with_window("kanata-gui-test");
        parts
    };
    let mut ui = Ui::start(parts());
    assert_eq!(ui.order(), Order::Restore(WindowState::default()));
    assert_eq!(ui.order(), Order::Show);
    let sized = WindowState {
        width: Some(800),
        height: Some(500),
        maximized: false,
    };
    ui.session.window_state(sized);
    ui.session.window_closed();
    assert_eq!(ui.order(), Order::Quit { code: 0 });
    drop(ui);

    let mut ui = Ui::start(parts());
    assert_eq!(ui.order(), Order::Restore(sized));
    ui.session.window_state(WindowState {
        width: Some(1920),
        height: Some(1080),
        maximized: true,
    });
    ui.session.quit_chosen();
    assert_eq!(ui.order(), Order::Show);
    assert_eq!(ui.order(), Order::Quit { code: 0 });
    drop(ui);

    let mut ui = Ui::start(parts());
    assert_eq!(
        ui.order(),
        Order::Restore(WindowState {
            maximized: true,
            ..sized
        })
    );
}

#[test]
fn an_untrusted_window_file_is_reported_and_the_window_takes_its_own_size() {
    let world = World::new(hold);
    let mut parts = world.parts();
    parts.dirs = parts.dirs.with_window("kanata-gui-test");
    let dir = parts.dirs.window.clone().unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.toml"), "version = 1\nwidth = 0\n").unwrap();
    let mut ui = Ui::start(parts);
    let problem = ui.until("the problem", |e| match e {
        Event::SettingsProblem(p) => Some(p.clone()),
        _ => None,
    });
    assert_eq!(problem.path(), dir.join("state.toml"));
    assert_eq!(ui.order(), Order::Restore(WindowState::default()));
}

#[test]
fn a_frontend_without_a_window_gets_no_restore() {
    let world = World::new(hold);
    let mut ui = Ui::start(world.parts());
    assert_eq!(ui.order(), Order::Show);
}

#[test]
fn quit_does_not_ask_when_kanata_does_not_run() {
    let world = World::new(hold);
    let mut ui = Ui::start(world.parts());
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
    let mut ui = Ui::start(world.parts());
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
        shown: InstanceId::Default,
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

#[test]
fn the_words_of_a_state_are_messages_the_headless_frontend_gets_too() {
    use crate::state::KanataState;
    use kanata_gui_core::service::SystemdError;
    use kanata_gui_core::text::Message;

    let state = KanataState {
        unit: Unit::Unreachable(SystemdError("systemctl: not found".into())),
        layer: Some("base".into()),
        ..KanataState::default()
    };
    let words = state.words();
    assert_eq!(
        words.failure,
        Some(Message::SystemdUnreachable {
            detail: "systemctl: not found".into()
        })
    );
    assert_eq!(
        words.layer,
        Message::LayerName {
            name: "base".into()
        }
    );
    assert_eq!(KanataState::default().words().layer, Message::NoLayer);
    assert_eq!(words.journal_title, Message::JournalTitle { count: 0 });
}

/// A kanata that greets the link on its base layer and then reports the layer `nav`.
fn goes_to_nav(conn: &mut Conn) {
    conn.handshake();
    conn.send("layer_change_nav");
    conn.hold();
}

impl Ui {
    fn keyboard(&mut self, what: &str, wanted: impl Fn(&KeyboardView) -> bool) -> KeyboardView {
        self.until(what, |e| match e {
            Event::Keyboard(view) if wanted(view) => Some((**view).clone()),
            _ => None,
        })
    }
}

#[test]
fn the_keyboard_follows_the_layout_and_shows_the_active_preset_on_the_shown_layer() {
    const KEY_H: u16 = 35;
    const KEY_LEFT: u16 = 105;
    let world = World::new(goes_to_nav);
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers.push(Layer {
        id: LayerId(1),
        name: "nav".to_owned(),
        keys: BTreeMap::from([(KEY_H, Action::Key { code: KEY_LEFT })]),
    });
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &preset)
        .unwrap();
    let mut ui = Ui::start(world.parts());
    // the labels come first, then the keyboard drawn with them
    ui.layout();
    let first = ui.keyboard("the first keyboard", |_| true);
    assert_eq!(first.keys.len(), 105);
    assert_eq!(first.layer.as_deref(), Some("base"));
    assert!(first.keys.iter().all(|k| !k.remapped));

    // kanata's layer does not choose the shown one unless the setting asks for it
    ui.session.start_kanata();
    ui.state("kanata on nav", |s| s.layer.as_deref() == Some("nav"));
    ui.session.show_layer(LayerId(1));
    let nav = ui.keyboard("the layer nav", |v| v.layer.as_deref() == Some("nav"));
    let h = nav.keys.iter().find(|k| k.code == KEY_H).unwrap();
    assert!(h.remapped && !h.transparent);
    assert!(nav.layers[1].shown);

    // a German layout: the key that types Y on a US one types Z
    world.layout.set(Some(found(Source::Kde, "de", "")));
    let de = ui.keyboard("the German labels", |v| {
        v.keys
            .iter()
            .any(|k| k.code == 21 && k.label == Message::KeyText { text: "Z".into() })
    });
    assert_eq!(de.layer.as_deref(), Some("nav"));
}

#[test]
fn another_active_preset_shows_its_base_layer_though_it_has_the_shown_layers_id() {
    let world = World::new(hold);
    let dirs = world.dirs();
    let store = Store::open(&dirs.config).unwrap();
    for (name, layer) in [("default", "nav"), ("work", "fn")] {
        let mut preset = Preset::new(LayoutId::Ansi);
        preset.layers.push(Layer {
            id: LayerId(1),
            name: layer.to_owned(),
            keys: BTreeMap::new(),
        });
        store.save(name, &preset).unwrap();
    }
    fs::create_dir_all(&dirs.state).unwrap();
    fs::write(
        dirs.state.join("state.toml"),
        "version = 1\nactive_preset = \"work\"\n",
    )
    .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.keyboard("work's base layer", |v| {
        v.layers.get(1).is_some_and(|t| t.name == "fn")
    });
    ui.session.show_layer(LayerId(1));
    ui.keyboard("the layer fn", |v| v.layer.as_deref() == Some("fn"));

    // work is gone: the start runs default, which shows its base layer and not its own layer 1
    fs::remove_file(dirs.config.join("presets/work.json")).unwrap();
    ui.session.start_kanata();
    let view = ui.keyboard("default's keyboard", |v| {
        v.layers.get(1).is_some_and(|t| t.name == "nav")
    });
    assert_eq!(view.layer.as_deref(), Some("base"));
    assert!(view.layers[0].shown);
}

impl Ui {
    fn refused(&mut self) -> Message {
        self.until("a refused change to the layers", |e| match e {
            Event::LayerRefused(m) => Some(m.clone()),
            _ => None,
        })
    }
}

#[test]
fn the_layers_are_added_renamed_moved_and_deleted_as_unapplied_changes() {
    const KEY_CAPSLOCK: u16 = 58;
    const KEY_H: u16 = 35;
    let world = World::new(hold);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.layout();
    ui.keyboard("the preset", |v| v.layers.len() == 1);
    let names = |v: &KeyboardView| v.layers.iter().map(|t| t.name.clone()).collect::<Vec<_>>();

    // an added layer is shown, and a key change goes to it
    ui.session.add_layer(" nav ".to_owned());
    let added = ui.keyboard("the layer nav", |v| v.layer.as_deref() == Some("nav"));
    let nav = added.layers[1].id;
    assert_eq!(names(&added), ["base", "nav"]);
    ui.until("the unapplied layer", |e| {
        matches!(e, Event::Changes(c) if c.unapplied).then_some(())
    });
    ui.session.set_key(KEY_H, Action::NoOp);
    ui.keyboard("H on nav", |v| {
        v.keys
            .iter()
            .any(|k| k.code == KEY_H && k.remapped && !k.transparent)
    });

    // a name that is taken or empty is refused
    ui.session.add_layer("NAV".to_owned());
    assert_eq!(
        ui.refused(),
        Message::LayerNameTaken {
            name: "NAV".to_owned()
        }
    );
    ui.session.rename_layer(nav, " ".to_owned());
    assert_eq!(ui.refused(), Message::LayerNameEmpty);

    // the base layer: Caps Lock holds nav, which a rename and a move keep
    ui.session.show_layer(added.layers[0].id);
    ui.keyboard("the base layer", |v| v.layer.as_deref() == Some("base"));
    ui.session
        .set_key(KEY_CAPSLOCK, Action::LayerWhileHeld { layer: nav });
    ui.session.add_layer("sym".to_owned());
    ui.session.rename_layer(nav, "Nav keys".to_owned());
    ui.session.move_layer(nav, 2);
    let moved = ui.keyboard("the layers moved", |v| {
        names(v) == ["base", "sym", "Nav keys"]
    });
    assert_eq!(moved.layer.as_deref(), Some("sym"));
    let question = moved.layers[2].delete_question.clone().unwrap();
    assert_eq!(
        kanata_gui_core::text::english(&question),
        "1 key points at Nav keys. Deleting the layer resets it."
    );
    // the base layer stays first
    ui.session.move_layer(added.layers[0].id, 1);
    assert_eq!(ui.refused(), Message::LayerNotChanged);
    ui.session.delete_layer(added.layers[0].id);
    assert_eq!(ui.refused(), Message::LayerNotChanged);

    // a delete resets the keys that point at the layer, and the base layer shows in place of a deleted one
    ui.session.show_layer(nav);
    ui.keyboard("Nav keys", |v| v.layer.as_deref() == Some("Nav keys"));
    ui.session.delete_layer(nav);
    let deleted = ui.keyboard("nav deleted", |v| names(v) == ["base", "sym"]);
    assert_eq!(deleted.layer.as_deref(), Some("base"));
    assert!(deleted.keys.iter().all(|k| !k.remapped));

    // Discard takes the layers back
    ui.session.discard_changes();
    let discarded = ui.keyboard("the changes discarded", |v| v.layers.len() == 1);
    assert_eq!(discarded.layer.as_deref(), Some("base"));
}

#[test]
fn without_a_preset_the_keyboard_is_the_layout_of_the_settings() {
    let world = World::new(hold);
    let mut ui = Ui::start(world.parts());
    assert_eq!(ui.keyboard("the first keyboard", |_| true).keys.len(), 104);
    ui.session.change_settings(Settings {
        layout: Some(LayoutId::Abnt2),
        ..Settings::default()
    });
    let abnt2 = ui.keyboard("the ABNT2 keyboard", |_| true);
    assert_eq!((abnt2.keys.len(), abnt2.layer), (107, None));
}

impl Ui {
    fn access(&mut self) -> Access {
        self.until("the keyboard access", |e| match e {
            Event::Access(a) => Some(a.clone()),
            _ => None,
        })
    }

    fn setup_ended(&mut self) -> (Verb, SetupOutcome) {
        self.until("the end of a setup", |e| match e {
            Event::SetupEnded { verb, outcome } => Some((*verb, outcome.clone())),
            _ => None,
        })
    }
}

#[test]
fn the_setup_runs_off_the_ui_thread_and_the_access_is_read_again_after_it() {
    let world = World::new(hold);
    world.access.set(UinputAccess::NotMember);
    let mut ui = Ui::start(world.parts());
    let first = ui.access();
    assert_eq!(first.uinput, UinputAccess::NotMember);
    assert_eq!(first.setup, UinputSetup::Polkit);
    assert!(first.offers_setup());
    assert_eq!(first.message(), Some(Message::AccessNeeded));

    ui.session.set_up_access();
    let running = ui.access();
    assert!(running.busy);
    assert!(!running.offers_setup());
    let after = ui.access();
    assert!(!after.busy);
    assert_eq!(
        after.uinput,
        UinputAccess::NeedsRelogin {
            group: "uinput".into()
        }
    );
    assert_eq!(after.message(), Some(Message::AccessNeedsRelogin));
    assert_eq!(ui.setup_ended(), (Verb::Add, SetupOutcome::Done(Verb::Add)));

    ui.session.remove_access();
    assert!(ui.access().busy);
    assert_eq!(ui.access().uinput, UinputAccess::NotMember);
    assert_eq!(
        ui.setup_ended(),
        (Verb::Remove, SetupOutcome::Done(Verb::Remove))
    );
    assert_eq!(world.access.runs(), [Verb::Add, Verb::Remove]);
}

#[test]
fn a_dismissed_prompt_changes_nothing() {
    let world = World::new(hold);
    world.access.set(UinputAccess::NotMember);
    world.access.answer(Some(SetupOutcome::Dismissed));
    let mut ui = Ui::start(world.parts());
    ui.access();
    ui.session.set_up_access();
    ui.access();
    let after = ui.access();
    assert_eq!(after.uinput, UinputAccess::NotMember);
    assert!(after.offers_setup());
    let (_, outcome) = ui.setup_ended();
    assert_eq!(outcome.message(), Message::SetupDismissed);
}

#[test]
fn a_flatpak_never_runs_the_helper_and_answers_with_the_hosts_commands() {
    let world = World::new(hold);
    world.access.set(UinputAccess::NotMember);
    let mut parts = world.parts();
    parts.sandbox = Sandbox::Flatpak {
        files: "/var/lib/flatpak/app/x/current/active/files".into(),
    };
    let mut ui = Ui::start(parts);
    let access = ui.access();
    assert!(!access.offers_setup());
    assert!(matches!(
        access.message(),
        Some(Message::SetupOnHost { .. })
    ));
    ui.session.set_up_access();
    let (verb, outcome) = ui.setup_ended();
    assert_eq!(verb, Verb::Add);
    assert!(matches!(outcome, SetupOutcome::OnHost(ref commands) if !commands.is_empty()));
    assert_eq!(world.access.runs(), []);
}

#[test]
fn a_flatpaks_autostart_answer_is_kept_for_the_next_run() {
    let world = World::new(hold);
    let mut parts = world.parts();
    parts.sandbox = Sandbox::Flatpak {
        files: "/var/lib/flatpak/app/x/current/active/files".into(),
    };
    let mut ui = Ui::start(parts);
    ui.session.set_autostart(true);
    ui.until("the answer", |e| {
        matches!(e, Event::Autostart(crate::AutostartState::Enabled)).then_some(())
    });
    let kept = kanata_gui_core::settings::Slot::<kanata_gui_core::settings::State>::open(
        &world.dirs().state,
    );
    assert!(kept.value().autostart);
}

impl Ui {
    /// Undoes the setup; the access as the end of the undo left it, and how the undo ended.
    fn undo(&mut self, delete_data: bool) -> (Access, Undone) {
        self.session.undo_setup(delete_data);
        let last = std::cell::RefCell::new(None);
        let undone = self.until("the end of the undo", |e| match e {
            Event::Access(a) => {
                *last.borrow_mut() = Some(a.clone());
                None
            }
            Event::Undone(u) => Some(u.clone()),
            _ => None,
        });
        (last.into_inner().expect("the access is told first"), undone)
    }
}

/// A world whose kanata runs from our unit, with a preset and settings on disk, and the user in the groups.
fn set_up_world() -> (World, Ui) {
    let world = World::new(hold);
    let dirs = world.dirs();
    Store::open(&dirs.config)
        .unwrap()
        .save("work", &Preset::new(LayoutId::Ansi))
        .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.session.start_kanata();
    ui.state("kanata running", |s| s.unit == Unit::Running && !s.busy);
    // the groups were added after this session started
    world.access.set(UinputAccess::NeedsRelogin {
        group: "uinput".into(),
    });
    (world, ui)
}

#[test]
fn undoing_the_setup_removes_the_unit_and_the_groups_and_keeps_the_data() {
    let (world, mut ui) = set_up_world();
    let unit = world
        .dirs()
        .units
        .join(kanata_gui_core::service::TEMPLATE_NAME);
    assert!(unit.exists());

    let (access, undone) = ui.undo(false);
    assert!(undone.worked());
    assert_eq!(undone.data, Data::Kept);
    assert_eq!(undone.access, SetupOutcome::Done(Verb::Remove));
    assert_eq!(
        undone.messages(),
        [
            Message::UndoUnitRemoved,
            Message::UndoDataKept,
            Message::SetupRemoved
        ]
    );
    assert!(!unit.exists());
    assert_eq!(world.access.runs(), [Verb::Remove]);
    assert!(world.dirs().config.join("presets/work.json").exists());
    assert!(!access.busy);
    assert_eq!(access.uinput, UinputAccess::NotMember);
}

#[test]
fn undoing_the_setup_deletes_the_data_when_asked() {
    let (world, mut ui) = set_up_world();
    let dirs = world.dirs();
    assert!(dirs.state.exists());

    let (_, undone) = ui.undo(true);
    assert!(undone.worked());
    assert_eq!(undone.data, Data::Deleted);
    assert!(!dirs.config.exists());
    assert!(!dirs.state.exists());

    // the list is read again, and finds none of the presets the deleted state kept
    ui.session.select_preset("work".to_owned());
    ui.until("the refusal", |e| {
        matches!(e, Event::PresetRefused(_)).then_some(())
    });
    assert!(!dirs.state.exists());
}

#[test]
fn a_helper_that_is_refused_leaves_the_groups_and_does_not_stop_the_other_steps() {
    let (world, mut ui) = set_up_world();
    world.access.answer(Some(SetupOutcome::NotAuthorized));

    let (access, undone) = ui.undo(false);
    assert!(!undone.worked());
    assert!(undone.unit.is_ok());
    assert_eq!(undone.access, SetupOutcome::NotAuthorized);
    assert_eq!(undone.messages()[2], Message::SetupNotAuthorized);
    assert!(!access.busy);
    assert_eq!(
        access.uinput,
        UinputAccess::NeedsRelogin {
            group: "uinput".into()
        }
    );
}

#[test]
fn a_flatpak_undoes_the_unit_and_hands_the_groups_to_the_user() {
    let world = World::new(hold);
    let mut parts = world.parts();
    parts.sandbox = Sandbox::Flatpak {
        files: "/var/lib/flatpak/app/x/current/active/files".into(),
    };
    let mut ui = Ui::start(parts);
    let (_, undone) = ui.undo(false);
    assert!(undone.worked());
    let SetupOutcome::OnHostRemoval(commands) = &undone.access else {
        panic!(
            "a Flatpak shows the host's commands, got {:?}",
            undone.access
        );
    };
    assert!(commands.iter().all(|c| c.contains("gpasswd -d")));
    assert_eq!(world.access.runs(), []);
}

/// A kanata that answers `RequestCurrentLayerName` with the layer `nav`, as one on that layer does; the first
/// connection ends right after, as a restart does, and the next is held.
fn answers_current_layer(conn: &mut Conn) {
    conn.handshake();
    let ask =
        kanata_gui_core::kanata::tcp::fake::fixture("client_request_current_layer_name").trim_end();
    while let Some(line) = conn.recv() {
        if line == ask {
            conn.send("current_layer_name");
            if conn.index == 0 {
                return;
            }
        }
    }
}

fn base_and_nav() -> Preset {
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers.push(Layer {
        id: LayerId(1),
        name: "nav".to_owned(),
        keys: BTreeMap::new(),
    });
    preset
}

fn active_tabs(view: &KeyboardView) -> Vec<&str> {
    view.layers
        .iter()
        .filter(|t| t.active)
        .map(|t| t.name.as_str())
        .collect()
}

#[test]
fn the_tab_of_kanatas_layer_is_marked_only_while_the_shown_preset_is_what_runs() {
    const KEY_H: u16 = 35;
    let world = World::new(goes_to_nav);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &base_and_nav())
        .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.layout();
    let none = ui.keyboard("the first keyboard", |v| v.layers.len() == 2);
    assert_eq!(active_tabs(&none), Vec::<&str>::new());

    ui.session.start_kanata();
    let marked = ui.keyboard("nav marked", |v| active_tabs(v) == ["nav"]);
    // marking the tab does not switch to it
    assert!(marked.layers[0].shown);

    // an unapplied change: the shown preset is no longer what kanata runs
    ui.session.set_key(KEY_H, Action::NoOp);
    ui.keyboard("no tab marked", |v| active_tabs(v).is_empty());
    ui.session.discard_changes();
    ui.keyboard("nav marked again", |v| active_tabs(v) == ["nav"]);

    // kanata on a layer the shown preset does not have (another preset's): no tab
    drop(ui);
    let world = World::new(goes_to_nav);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &Preset::new(LayoutId::Iso))
        .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.layout();
    ui.session.start_kanata();
    ui.state("kanata on nav", |s| s.layer.as_deref() == Some("nav"));
    let view = ui.keyboard("the keyboard", |v| v.layers.len() == 1);
    assert_eq!(active_tabs(&view), Vec::<&str>::new());
}

#[test]
fn the_shown_layer_follows_kanatas_when_asked_and_the_setting_is_kept() {
    let world = World::new(goes_to_nav);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &base_and_nav())
        .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.layout();
    ui.keyboard("the preset", |v| v.layers.len() == 2);
    ui.session.start_kanata();
    ui.keyboard("nav marked", |v| active_tabs(v) == ["nav"]);
    assert_eq!(
        ui.keyboard("shown", |_| true).layer.as_deref(),
        Some("base")
    );

    ui.session.set_follow_layer(true);
    ui.until("the setting", |e| {
        matches!(e, Event::Settings(s) if s.follow_layer).then_some(())
    });
    ui.keyboard("nav shown", |v| {
        v.layer.as_deref() == Some("nav") && v.layers[1].shown
    });
    let file = fs::read_to_string(world.dirs().config.join("settings.toml")).unwrap();
    assert!(file.contains("follow_layer = true"), "{file}");

    // a tab the user picks stays shown until kanata's layer changes again
    ui.session.show_layer(LayerId(0));
    ui.keyboard("base shown", |v| v.layers[0].shown);
}

#[test]
fn a_reconnect_asks_for_the_current_layer_again() {
    let world = World::new(answers_current_layer);
    Store::open(&world.dirs().config)
        .unwrap()
        .save("default", &base_and_nav())
        .unwrap();
    let mut ui = Ui::start(world.parts());
    ui.layout();
    ui.session.start_kanata();
    ui.keyboard("nav marked", |v| active_tabs(v) == ["nav"]);
    ui.until("the link lost and back", |e| {
        matches!(e, Event::Kanata(s) if matches!(s.link, Link::Lost)).then_some(())
    });
    ui.keyboard("nav marked after the reconnect", |v| {
        active_tabs(v) == ["nav"]
    });
    let asks = world
        .tcp
        .received()
        .iter()
        .filter(|l| {
            l.as_str()
                == kanata_gui_core::kanata::tcp::fake::fixture("client_request_current_layer_name")
                    .trim_end()
        })
        .count();
    assert!(asks >= 2, "asked {asks} times");
}

impl Ui {
    fn changes(&mut self, what: &str, wanted: impl Fn(&crate::Changes) -> bool) {
        self.until(what, |e| match e {
            Event::Changes(c) if wanted(c) => Some(()),
            _ => None,
        });
    }
}

/// kanata runs the default preset on trial after a key change: the class of the apply the session made, which tells
/// whether it reloaded kanata or restarted it.
fn class_of_apply(world: &World, before_apply: impl FnOnce(&mut Ui)) -> Class {
    const KEY_CAPSLOCK: u16 = 58;
    let mut ui = Ui::start(world.parts());
    ui.session.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    ui.session.start_kanata();
    ui.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    ui.changes("an editable preset", |c| c.editable && !c.unapplied);
    ui.session.set_key(KEY_CAPSLOCK, Action::NoOp);
    ui.changes("the change", |c| c.unapplied);
    before_apply(&mut ui);
    ui.session.apply_changes();
    let applied = ui.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "the apply works");
    revert::read(&world.dirs().state)
        .unwrap()
        .expect("the apply left a record")
        .class
}

/// A kanata that tells each connection it was reloaded from a file of someone else's, a moment after the start,
/// then moves to the layer `marker`: the session hears the two in order, so the layer shows the reload was heard.
fn reloaded_elsewhere(conn: &mut Conn) {
    conn.handshake();
    // after the start has taken its answer: what comes later is heard by the session
    std::thread::sleep(Duration::from_millis(100));
    conn.send("config_file_reload");
    conn.send_raw("{\"LayerChange\":{\"new\":\"marker\"}}\n");
    while let Some(line) = conn.recv() {
        if line.contains("Reload") {
            conn.send("status_ok");
            conn.send("reload_result_ok");
        } else if line.contains("RequestCurrentLayerName") {
            conn.send_raw("{\"CurrentLayerName\":{\"name\":\"base\"}}\n");
        }
    }
}

#[test]
fn a_change_to_what_the_app_started_is_reloaded() {
    let world = World::new(hold);
    assert_eq!(class_of_apply(&world, |_| {}), Class::Reload);
}

#[test]
fn a_reload_of_another_file_heard_by_the_session_makes_the_apply_a_restart() {
    let world = World::new(reloaded_elsewhere);
    let class = class_of_apply(&world, |ui| {
        ui.state("the layer after the reload", |s| {
            s.layer.as_deref() == Some("marker")
        });
    });
    assert_eq!(class, Class::Restart);
}

#[test]
fn a_kanata_started_with_another_config_makes_the_apply_a_restart() {
    let world = World::new(hold);
    // the start reads the process's command line before it answers
    *world.running_config.lock().unwrap() = RunningConfig::File("/home/user/mine.kbd".into());
    assert_eq!(class_of_apply(&world, |_| {}), Class::Restart);

    // a command line with no config is kanata's default one
    let world = World::new(hold);
    *world.running_config.lock().unwrap() = RunningConfig::Default;
    assert_eq!(class_of_apply(&world, |_| {}), Class::Restart);

    // a kanata on the app's own file is not one, and a command line that cannot be read says nothing
    let world = World::new(hold);
    *world.running_config.lock().unwrap() =
        RunningConfig::File(world.dirs().state.join("active@default.kbd"));
    assert_eq!(class_of_apply(&world, |_| {}), Class::Reload);
    let world = World::new(hold);
    assert_eq!(class_of_apply(&world, |_| {}), Class::Reload);
}

const KEY_CAPSLOCK_TRIAL: u16 = 58;

/// A session applies a change to the default preset and goes away with it on trial: the record and the timer stay.
fn left_on_trial(world: &World) {
    drop(applied_ui(world));
}

/// A session that applied a change to the default preset, which is on trial.
fn applied_ui(world: &World) -> Ui {
    let mut ui = Ui::start(world.parts());
    ui.session.change_settings(Settings {
        layout: Some(LayoutId::Ansi),
        ..Settings::default()
    });
    ui.session.start_kanata();
    ui.until("the start", |e| match e {
        Event::Started(r) => Some(r.is_ok()),
        _ => None,
    });
    ui.changes("an editable preset", |c| c.editable && !c.unapplied);
    ui.session.set_key(KEY_CAPSLOCK_TRIAL, Action::NoOp);
    ui.changes("the change", |c| c.unapplied);
    ui.session.apply_changes();
    let applied = ui.until("the apply", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "the apply works");
    ui.changes("the countdown", |c| c.revert_in.is_some());
    ui
}

fn default_capslock(world: &World) -> Option<Action> {
    let Loaded::App(preset) = Store::open(&world.dirs().config)
        .unwrap()
        .load("default")
        .unwrap()
    else {
        panic!("the default preset is an app preset");
    };
    preset.layers[0].keys.get(&KEY_CAPSLOCK_TRIAL).cloned()
}

#[test]
fn keep_in_a_new_session_saves_the_preset_the_old_one_put_on_trial() {
    let world = World::new(hold);
    left_on_trial(&world);
    assert_eq!(default_capslock(&world), None, "on trial it is not saved");

    let mut ui = Ui::start(world.parts());
    ui.changes(
        "the countdown of the old session",
        crate::Changes::offers_keep,
    );
    ui.session.keep_changes();
    let answered = ui.until("the answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(answered, crate::Answered::Kept);
    assert_eq!(default_capslock(&world), Some(Action::NoOp));
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
    // the new session shows the preset as it is stored, with nothing left to apply
    ui.changes("nothing on trial or unapplied", |c| {
        c.revert_in.is_none() && !c.unapplied
    });
}

#[test]
fn revert_in_a_new_session_restores_what_ran_and_saves_nothing() {
    let world = World::new(hold);
    left_on_trial(&world);

    let mut ui = Ui::start(world.parts());
    ui.changes(
        "the countdown of the old session",
        crate::Changes::offers_keep,
    );
    ui.session.revert_changes();
    let answered = ui.until("the answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(answered, crate::Answered::Reverted);
    assert_eq!(default_capslock(&world), None);
    assert_eq!(revert::read(&world.dirs().state).unwrap(), None);
    ui.changes("nothing on trial or unapplied", |c| {
        c.revert_in.is_none() && !c.unapplied
    });
}

#[test]
fn keep_refuses_a_trial_it_does_not_understand_and_the_countdown_goes_on() {
    let world = World::new(hold);
    left_on_trial(&world);
    let path = world.dirs().state.join(revert::RECORD_FILE);
    // a newer build's kind of trial
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("kind = \"app\""), "{text}");
    let text = text.replace("kind = \"app\"", "kind = \"macro\"");
    fs::write(&path, text).unwrap();

    let mut ui = Ui::start(world.parts());
    ui.changes("the countdown", crate::Changes::offers_keep);
    ui.session.keep_changes();
    let answered = ui.until("the answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    });
    assert!(
        matches!(answered, crate::Answered::Failed(_)),
        "{answered:?}"
    );
    assert!(revert::read(&world.dirs().state).unwrap().is_some());
    assert_eq!(default_capslock(&world), None);
    // the user can still revert it
    ui.session.revert_changes();
    ui.until("the revert", |e| {
        matches!(e, Event::Answered(crate::Answered::Reverted)).then_some(())
    });
}

fn answer_of(ui: &mut Ui) -> crate::Answered {
    ui.until("the answer", |e| match e {
        Event::Answered(a) => Some(a.clone()),
        _ => None,
    })
}

#[test]
fn a_keep_in_another_session_is_shown_as_kept_by_the_one_that_applied() {
    let world = World::new(hold);
    let mut a = applied_ui(&world);
    let mut b = Ui::start(world.parts());
    b.changes(
        "the countdown of the other session",
        crate::Changes::offers_keep,
    );
    b.session.keep_changes();
    assert_eq!(answer_of(&mut b), crate::Answered::Kept);

    // A hears it from the marker the Keep left: kept, not reverted, and what it ran on trial is its preset now
    assert_eq!(answer_of(&mut a), crate::Answered::Kept);
    a.changes("nothing on trial or unapplied", |c| {
        c.revert_in.is_none() && !c.unapplied
    });
    assert_eq!(default_capslock(&world), Some(Action::NoOp));
}

#[test]
fn a_revert_in_another_session_is_shown_as_reverted_by_the_one_that_applied() {
    let world = World::new(hold);
    let mut a = applied_ui(&world);
    let mut b = Ui::start(world.parts());
    b.changes(
        "the countdown of the other session",
        crate::Changes::offers_keep,
    );
    b.session.revert_changes();
    assert_eq!(answer_of(&mut b), crate::Answered::Reverted);

    assert_eq!(answer_of(&mut a), crate::Answered::Reverted);
    // the change is unapplied again, as after its own Revert
    a.changes("the change unapplied", |c| {
        c.revert_in.is_none() && c.unapplied
    });
    assert_eq!(default_capslock(&world), None);
}

#[test]
fn a_record_that_went_without_a_marker_is_not_claimed_as_reverted() {
    let world = World::new(hold);
    let mut a = applied_ui(&world);
    fs::remove_file(world.dirs().state.join(revert::RECORD_FILE)).unwrap();
    a.changes("no countdown", |c| c.revert_in.is_none());
    assert!(
        !a.seen.iter().any(|e| matches!(
            e,
            Event::Answered(crate::Answered::Reverted | crate::Answered::Kept)
        )),
        "{:#?}",
        a.seen
    );
}

#[test]
fn a_keep_in_a_session_that_read_the_state_before_a_switch_marks_the_switched_preset() {
    let world = kept_world(&["default", "work"], "[\"default\"]");
    let state = world.dirs().state.join("state.toml");
    let mut a = Ui::start(world.parts());
    a.session.start_kanata();
    a.until("the start", |e| {
        matches!(e, Event::Started(Ok(_))).then_some(())
    });
    a.session.switch_preset("work".to_owned());
    let applied = a.until("the switch", |e| match e {
        Event::Applied(r) => Some(r.is_ok()),
        _ => None,
    });
    assert!(applied, "the switch works");
    drop(a);
    let after = fs::read_to_string(&state).unwrap();
    assert!(after.contains("active_preset = \"work\""), "{after}");

    // a session that read the state before the switch wrote it still knows "default" as the active preset
    fs::write(
        &state,
        after.replace("active_preset = \"work\"", "active_preset = \"default\""),
    )
    .unwrap();
    let mut b = Ui::start(world.parts());
    b.changes(
        "the countdown of the other session",
        crate::Changes::offers_keep,
    );
    // the switch wrote the state after B read it
    fs::write(&state, &after).unwrap();
    b.session.keep_changes();
    let answer = answer_of(&mut b);
    assert_eq!(answer, crate::Answered::Kept, "{:#?}", b.seen);
    kept_becomes(&world.dirs(), "kept = [\"default\", \"work\"]");
}

#[test]
fn an_imported_geometry_is_saved_picked_and_used_by_a_new_preset() {
    let world = World::new(hold);
    let dirs = world.dirs();
    fs::create_dir_all(&dirs.config).unwrap();
    let file = dirs.config.join("corne-info.json");
    fs::write(
        &file,
        include_str!("../../core/src/geometry/fixtures/corne-info.json"),
    )
    .unwrap();
    let mut ui = Ui::start(world.parts());

    ui.session.import_geometry(file, None);
    let draft = ui.until("the draft", |e| match e {
        Event::GeometryDraft(draft) => Some((**draft).clone()),
        _ => None,
    });
    assert_eq!(draft.name, "Corne");
    assert_eq!(draft.keys.len(), 42);

    // the keys the legends do not name are refused, and the draft is kept
    let suggested: Vec<Option<u16>> = draft.keys.iter().map(|k| k.suggested).collect();
    ui.session
        .save_geometry("Corne".to_owned(), suggested.clone());
    let refusal = ui.until("the refusal", |e| match e {
        Event::GeometryRefused(message) => Some(message.clone()),
        _ => None,
    });
    assert!(
        matches!(refusal, Message::GeometryUnassigned { .. }),
        "{refusal:?}"
    );

    let mut spare = [42, 54, 125, 29, 97, 100].into_iter();
    let codes = suggested
        .into_iter()
        .map(|c| c.or_else(|| spare.next()))
        .collect();
    ui.session.save_geometry("Corne".to_owned(), codes);
    let saved = ui.until("the geometry saved", |e| match e {
        Event::GeometrySaved(saved) => Some(saved.clone()),
        _ => None,
    });
    assert_eq!((saved.id.as_str(), saved.name.as_str()), ("corne", "Corne"));

    ui.session.pick_custom_layout(saved.id);
    ui.until("the checks with the geometry chosen", |e| match e {
        Event::Checks(checks) => (checks.custom_chosen.as_deref() == Some("corne")
            && checks.custom_layouts.len() == 1)
            .then_some(()),
        _ => None,
    });

    // a new preset is on the imported geometry
    ui.session.create_preset();
    ui.until("the new preset", |e| {
        matches!(e, Event::Presets(list) if !list.items.is_empty()).then_some(())
    });
    let store = Store::open(&dirs.config).unwrap();
    let entries = store.list().unwrap();
    let Loaded::App(preset) = store.load(&entries[0].name).unwrap() else {
        panic!("not an app preset");
    };
    assert_eq!(preset.geometry().keys.len(), 42);
}
