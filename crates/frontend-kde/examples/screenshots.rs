//! Takes the screenshots of the app's main pages (docs/screenshots, the metainfo's `<screenshots>`): the window's QML run
//! offscreen on the session's fakes, as the smoke test runs it, and each page written as a PNG by what the window drew.
//! It starts itself again as a child with `QT_QPA_PLATFORM=offscreen` and a fixed language, size and Breeze style, so two runs of one
//! commit draw the same. Run it with `sh scripts/dev/screenshots.sh`.
//!
//! cargo run -p kanata-gui-kde --example screenshots -- <output directory>
#![expect(
    clippy::expect_used,
    reason = "a developer's tool, as a test is: a step that cannot be taken stops the run with the step named"
)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::rc::Rc;
use std::time::{Duration, Instant};

use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_core::templates::Template;
use kanata_gui_core::text;
use kanata_gui_kde::App;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, Link, Order, Unit};

/// Set in the child's environment: take the screenshots into the directory it names.
const CHILD: &str = "KANATA_GUI_SHOTS_CHILD";
/// A guard against a hang, far longer than a loaded machine needs.
const WAIT: Duration = Duration::from_secs(60);
/// How long the window runs after a step, for the bindings and the transitions it starts.
const SETTLE: Duration = Duration::from_millis(400);
const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn main() -> ExitCode {
    if let Some(out) = std::env::var_os(CHILD) {
        child(Path::new(&out));
    }
    let Some(out) = std::env::args_os().nth(1) else {
        eprintln!("usage: cargo run -p kanata-gui-kde --example screenshots -- <output directory>");
        return ExitCode::from(2);
    };
    let out = PathBuf::from(out);
    // why: the child writes the files and the parent only sees that it succeeded
    std::fs::create_dir_all(&out).expect("the output directory");
    let exe = std::env::current_exe().expect("the example's own path");
    let style = std::env::var("KANATA_GUI_SCREENSHOT_STYLE")
        .unwrap_or_else(|_| "org.kde.desktop".to_owned());
    let mut command = Command::new(exe);
    if style == "org.kde.union" {
        command.env_remove("QT_QPA_PLATFORMTHEME");
    } else {
        command.env("QT_QPA_PLATFORMTHEME", "kde");
    }
    let status = command
        .env(CHILD, out.canonicalize().expect("the output directory"))
        .env("QT_QPA_PLATFORM", "xcb")
        .env("QSG_RENDER_LOOP", "threaded")
        // why: the same words, scale and style for every run, whatever the developer's session sets
        .env("LC_ALL", "C.UTF-8")
        .env("LANGUAGE", "en")
        .env("QT_SCALE_FACTOR", "1")
        .env("QT_ENABLE_HIGHDPI_SCALING", "0")
        // why: Breeze and its icons, what a KDE user sees; without them the buttons that are only an icon would be blank
        .env("XDG_CURRENT_DESKTOP", "KDE")
        .env("QT_QUICK_CONTROLS_STYLE", style)
        .status()
        .expect("the child starts");
    if status.success() {
        ExitCode::SUCCESS
    } else {
        eprintln!("screenshots: the child failed ({status})");
        ExitCode::FAILURE
    }
}

struct Window {
    app: App,
    seen: Rc<RefCell<Vec<Event>>>,
    next: usize,
    out: PathBuf,
}

impl Window {
    /// Runs the window until an event `wanted` takes, after the one the last call found.
    fn until(&mut self, what: &str, wanted: impl Fn(&Event) -> bool) {
        let end = Instant::now() + WAIT;
        loop {
            loop {
                let event = self.seen.borrow().get(self.next).cloned();
                let Some(event) = event else { break };
                self.next += 1;
                if wanted(&event) {
                    self.settle();
                    return;
                }
            }
            assert!(Instant::now() < end, "no {what} within {WAIT:?}");
            self.app.process_events();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn settle(&self) {
        let end = Instant::now() + SETTLE;
        while Instant::now() < end {
            self.app.process_events();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn press(&self, name: &str) {
        eprintln!("TRACE trigger {name} begin");
        assert!(
            self.app.trigger(name),
            "the window has no enabled action {name}"
        );
        eprintln!("TRACE trigger {name} returned; settling");
        self.settle();
        eprintln!("TRACE settle {name} returned");
    }

    /// Writes the window as `<name>.png`.
    fn shot(&self, name: &str) {
        let path = self.out.join(format!("{name}.png"));
        println!("capture: {name}");
        assert!(Command::new("magick").args(["import", "-window", "root"]).arg(&path).status().expect("X11 capture").success(), "{name} is not written");
        println!("screenshots: {}", path.display());
    }

    /// Chooses the action `kind` in the key edit panel.
    fn choose_kind(&self, kind: &str) {
        assert!(self.app.choose("keyKind", kind));
        self.settle();
    }

    /// Opens the key edit panel with the keyboard alone: Tab until a key has the focus, then Enter.
    fn open_panel(&self) {
        const KEY_TAB: i32 = 0x0100_0001;
        const KEY_RETURN: i32 = 0x0100_0004;
        for _ in 0..200 {
            if self.app.focused() == "keycap" {
                break;
            }
            assert!(self.app.press_key(KEY_TAB));
            self.settle();
        }
        assert_eq!(self.app.focused(), "keycap", "Tab reaches no key");
        assert!(self.app.press_key(KEY_RETURN));
        self.settle();
        assert!(self.app.shown("keyPanel"), "Enter opens no panel");
    }
}

fn assert_selected_style(app: &App) {
    if matches!(
        std::env::var("KANATA_GUI_SCREENSHOT_STYLE").as_deref(),
        Ok("org.kde.union")
    ) {
        assert_eq!(app.style_name(), "org.kde.union", "Union is not active");
    }
}

fn child(out: &Path) -> ! {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(101);
    }));
    let world = World::new(hold);
    let app = App::new(world.parts());
    assert!(app.loaded(), "the window's QML did not load");
    assert_selected_style(&app);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    app.listen(move |event| {
        log.borrow_mut().push(event.clone());
        true
    });
    let mut window = Window {
        app,
        seen,
        next: 0,
        out: out.to_path_buf(),
    };
    window.until(
        "the first state",
        |e| matches!(e, Event::Kanata(s) if s.unit == Unit::NotInstalled),
    );
    window.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show))
    });

    // Setup: the first-run checks
    window.press("checkAgain");
    window.until(
        "the checks running again",
        |e| matches!(e, Event::Checks(c) if c.busy),
    );
    window.until(
        "the checks run again",
        |e| matches!(e, Event::Checks(c) if !c.busy),
    );
    window.shot("setup");
    window.press("useThisLayout");
    window.until(
        "the checks passed",
        |e| matches!(e, Event::Checks(c) if c.passed()),
    );
    window.press("checksContinue");

    // the Keyboard page, with a preset that remaps Caps Lock to Esc, running
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    Store::open(&world.dirs().config)
        .and_then(|store| store.save("Caps Lock to Esc", &preset))
        .expect("the preset is saved");
    window.press("start");
    window.until("kanata running", |e| {
        matches!(e, Event::Kanata(s) if !s.busy && s.unit == Unit::Running && matches!(s.link, Link::Connected { .. }))
    });
    window.until(
        "the preset's keyboard",
        |e| matches!(e, Event::Keyboard(view) if view.layer.is_some()),
    );
    window.shot("keyboard");

    // the key edit panel on a key of the keyboard
    println!("open key panel");
    window.open_panel();
    println!("key panel opened");
    println!("choose tap hold");
    window.choose_kind("TapHold");
    println!("tap hold selected");
    window.shot("before-tap-choice");
    println!("press key choice");
    window.press("keyChoice0");
    println!("key choice pressed");
    window.shot("key-edit");
    window.choose_kind("Disable");
    window.press("keyPanelClose");
    let end = Instant::now() + WAIT;
    while window.app.shown("keyPanel") {
        assert!(Instant::now() < end, "the panel stays open");
        window.settle();
    }

    // the change on trial: the page asks to keep it or lets it revert
    window.until(
        "the unapplied change",
        |e| matches!(e, Event::Changes(c) if c.offers_apply()),
    );
    window.press("applyChanges");
    window.until(
        "the countdown",
        |e| matches!(e, Event::Changes(c) if c.offers_keep()),
    );
    window.shot("keep-or-revert");
    window.press("keepChanges");

    // the Presets page, with a preset made from a template
    window.press("presets");
    window.press("newFromTemplate");
    assert!(window.app.shown("templateDialog"));
    window.press("template1");
    let name = text::english(&Template::HomeRowMods.name());
    window.until(
        "the preset from the template",
        |e| matches!(e, Event::Presets(l) if l.get(&name).is_some()),
    );
    let end = Instant::now() + WAIT;
    while window.app.shown("templateDialog") {
        assert!(Instant::now() < end, "the dialog stays open");
        window.settle();
    }
    window.shot("presets");

    let Window { app, .. } = window;
    drop(app);
    std::process::exit(0)
}
