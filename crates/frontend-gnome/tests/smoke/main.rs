//! The smoke test of the GNOME frontend (ADR 0031): the window, each page and each dialog, run under Xvfb on the session's
//! fakes through what a user meets (kanata not there, the notice of a kanata used in place of the bundled one, the
//! first-run checks, every physical layout drawn, kanata running, stopped, failed with its journal, the diagnostic report,
//! the settings, the About dialog, the undo of the setup, the presets and the text editor, the preset's settings, the key
//! edit dialog with each kind of action, the changes applied, kept and discarded, the Quit question), each control on
//! screen named for a screen reader, logging no GTK warning or critical but the ones on [`KNOWN`], and quitting through
//! [`App::exec`] as `main` does, with exit code 0. The logic is the session's and the headless scenario's
//! (docs/testing.md); this proves that the templates load and bind and that the widgets send what the session takes.
//!
//! It starts itself again as a child under `xvfb-run`, with GDK's X11 backend and GSK's cairo renderer, so no GPU and no
//! Wayland compositor are needed, and GTK's test accessibility backend; the child runs the window on its main thread and
//! presses its widgets by their names. Then the parent reads what `GLib` logged on the child's stderr.

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

mod first_run;
mod keyboard;
mod preset_settings;
mod presets;
mod settings;
mod setup;

use std::cell::RefCell;
use std::io::Read as _;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kanata_gui_core::kanata::locate::{BundledProblem, Located};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_gnome::App;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{Event, KanataState, Link, Order, QuitNote, Settings, Unit};

/// Set in the child's environment: run the window.
const CHILD: &str = "KANATA_GUI_SMOKE_CHILD";
/// A guard against a hang, never the rule under test: far longer than a loaded machine needs.
pub const WAIT: Duration = Duration::from_secs(60);
/// The same guard on the whole child, its teardown included.
const CHILD_WAIT: Duration = Duration::from_secs(240);
/// How long the window runs after a step, for the bindings and the page transitions it starts.
const SETTLE: Duration = Duration::from_millis(150);

/// What `GLib` logs that is not the app's, each as the parts a message holds and why it is not ours. Any other warning or
/// critical fails the test.
const KNOWN: &[(&[&str], &str)] = &[];

pub const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn main() -> ExitCode {
    if std::env::var_os(CHILD).is_some() {
        child();
    }
    parent()
}

/// Runs the child under Xvfb and fails on a warning or critical it logged that is not on [`KNOWN`].
fn parent() -> ExitCode {
    let exe = std::env::current_exe().expect("the test's own path");
    let mut child = Command::new("xvfb-run")
        .args([
            "-a",
            "-s",
            "-screen 0 1280x1024x24 -nolisten tcp -nolisten local",
        ])
        .arg(exe)
        .env(CHILD, "1")
        .env("GDK_BACKEND", "x11")
        .env("GSK_RENDERER", "cairo")
        // why: GTK's own accessibility backend for tests, which keeps what each widget says for a screen reader without a bus
        .env("GTK_A11Y", "test")
        // why: a developer's own settings would hide warnings or change what is drawn
        .env_remove("G_DEBUG")
        .env_remove("G_MESSAGES_DEBUG")
        .env_remove("GTK_DEBUG")
        .env_remove("GTK_THEME")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("xvfb-run starts the child (the gnome image has it)");
    let mut pipe = child.stderr.take().expect("the child's stderr");
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        // why: a read that fails ends what is read; what came before it is still shown
        pipe.read_to_end(&mut text).ok();
        String::from_utf8_lossy(&text).into_owned()
    });
    let end = Instant::now() + CHILD_WAIT;
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child's status") {
            break Some(status);
        }
        if Instant::now() >= end {
            // why: the child is stopped because it hangs; a kill that fails finds it already gone
            child.kill().ok();
            child.wait().ok();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let stderr = reader.join().expect("the child's stderr is read");
    let Some(status) = status.filter(std::process::ExitStatus::success) else {
        eprintln!("smoke: the window's run failed or hung ({status:?}):\n{stderr}");
        return ExitCode::FAILURE;
    };
    let unexpected = unexpected(&stderr);
    if unexpected.is_empty() {
        println!("smoke: the window ran ({status}) with no warning of its own");
        return ExitCode::SUCCESS;
    }
    eprintln!(
        "smoke: {} warnings that are not on KNOWN:",
        unexpected.len()
    );
    for message in unexpected {
        eprintln!("{message}");
    }
    ExitCode::FAILURE
}

/// The warnings and criticals `GLib` logged in `stderr` (`<domain>-WARNING **` and `<domain>-CRITICAL **`, its default form)
/// that are not on [`KNOWN`].
fn unexpected(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|line| line.contains("-WARNING **") || line.contains("-CRITICAL **"))
        .filter(|line| {
            !KNOWN
                .iter()
                .any(|(parts, _)| parts.iter().all(|part| line.contains(part)))
        })
        .map(str::to_owned)
        .collect()
}

/// The window on its fakes, and the session's events as the window got them.
pub struct Window {
    pub app: App,
    pub seen: Rc<RefCell<Vec<Event>>>,
    /// Where [`Window::until`] looks next in `seen`.
    pub next: usize,
}

impl Window {
    fn open(world: &World) -> Self {
        // the bundled kanata is missing and the one the world has is used in its place: the window's notice shows
        let mut parts = world.parts();
        let locate = parts.kanata.clone();
        parts.kanata = Arc::new(move |chosen| match locate(chosen) {
            Located::Found {
                path,
                version,
                tcp_server,
                ..
            } => Located::Found {
                path,
                version,
                tcp_server,
                bundled_problem: Some(BundledProblem::Missing {
                    path: PathBuf::from("/usr/libexec/kanata-gui/kanata"),
                }),
            },
            other => other,
        });
        let app = App::new(parts).expect("the application registers");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        app.listen(move |event| {
            log.borrow_mut().push(event.clone());
            true
        });
        Self { app, seen, next: 0 }
    }

    /// Runs the window until an event `wanted` takes, after the one the last call found.
    pub(crate) fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
        let end = Instant::now() + WAIT;
        loop {
            loop {
                // why: a statement of its own, so the borrow ends before the window runs and its listener pushes
                let event = self.seen.borrow().get(self.next).cloned();
                let Some(event) = event else { break };
                self.next += 1;
                if let Some(found) = wanted(&event) {
                    self.settle();
                    return found;
                }
            }
            assert!(Instant::now() < end, "no {what} within {WAIT:?}");
            self.app.process_events();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The last event `wanted` takes among those seen so far, which may have come long before the page that shows it.
    pub(crate) fn last<T>(&self, wanted: impl Fn(&Event) -> Option<T>) -> Option<T> {
        self.seen.borrow().iter().rev().find_map(wanted)
    }

    pub(crate) fn state(
        &mut self,
        what: &str,
        wanted: impl Fn(&KanataState) -> bool,
    ) -> KanataState {
        self.until(what, |event| match event {
            Event::Kanata(state) if !state.busy && wanted(state) => Some(state.clone()),
            _ => None,
        })
    }

    /// Runs the window for [`SETTLE`].
    pub(crate) fn settle(&self) {
        let end = Instant::now() + SETTLE;
        while Instant::now() < end {
            self.app.process_events();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Runs the window until `done` holds, failing after [`WAIT`].
    pub(crate) fn wait_for(&self, what: &str, done: impl Fn(&App) -> bool) {
        let end = Instant::now() + WAIT;
        while !done(&self.app) {
            assert!(Instant::now() < end, "{what} within {WAIT:?}");
            self.settle();
        }
    }

    /// Fails on a control on screen that a screen reader would find without a name (#39).
    pub(crate) fn named(&self, at: &str) {
        let unnamed = self.app.unnamed_controls();
        assert!(
            unnamed.is_empty(),
            "on {at}, controls without a name: {unnamed:#?}"
        );
    }

    /// Presses the widget or the action named `name`, as a click does, and lets the window run.
    pub(crate) fn press(&self, name: &str) {
        assert!(
            self.app.trigger(name),
            "the window has no enabled widget or action {name}"
        );
        self.settle();
    }

    /// Answers the question on screen with `response`, and lets the window run.
    pub(crate) fn answer(&self, response: &str) {
        assert!(
            self.app.answer(response),
            "no question on screen answers {response}"
        );
        self.settle();
    }

    /// Types `text` into the field named `name`, and lets the window run.
    pub(crate) fn type_into(&self, name: &str, text: &str) {
        assert!(self.app.type_text(name, text), "no field {name} on screen");
        self.settle();
    }

    /// Chooses the action named `kind` in the key edit dialog, and lets the window run.
    pub(crate) fn choose_kind(&self, kind: &str) {
        assert!(self.app.choose_kind(kind), "no action {kind} is offered");
        self.settle();
    }

    /// Closes the dialogs on screen, and lets the window run.
    pub(crate) fn close_dialogs(&self) {
        assert!(self.app.close_dialogs() > 0, "no dialog to close");
        self.settle();
    }
}

/// The window's own parts: kanata failed with its journal, and the report of it put on the clipboard.
fn journal_and_diagnostics(window: &mut Window, world: &World) {
    world.systemd.set_crashing(true);
    window.press("win.start-kanata");
    window.until("the failed start", |e| {
        matches!(e, Event::Started(Err(_))).then_some(())
    });
    assert!(window.app.told().is_some(), "the failed start is not told");
    for _ in 0..4 {
        world.systemd.advance();
    }
    window.state("kanata failed", |s| matches!(s.unit, Unit::Failed { .. }));
    window.named("the failure and its banner");
    window.press("win.show-journal");
    assert!(
        window.app.shown("journalDialog"),
        "the journal is not shown"
    );
    window.named("the journal");
    window.close_dialogs();

    window.press("app.diagnostics");
    let report = window.until("the diagnostic report", |e| match e {
        Event::Diagnostics(text) => Some(text.clone()),
        _ => None,
    });
    assert!(report.contains("Unit: Failed"), "{report}");
}

/// The About dialog, named for a screen reader.
fn about(window: &Window) {
    window.press("app.about");
    window.named("the About dialog");
    window.close_dialogs();
}

/// Every physical layout drawn, the one picked on the checks (ANSI, from the fallback layout) last again.
fn every_layout(window: &mut Window) {
    for layout in LayoutId::ALL.into_iter().skip(1).chain([LayoutId::Ansi]) {
        window.app.session(|session| {
            session.change_settings(Settings {
                layout: Some(layout),
                ..Settings::default()
            });
        });
        window.until("the settings", |e| {
            matches!(e, Event::Settings(s) if s.layout == Some(layout)).then_some(())
        });
        window.until("the keyboard", |e| {
            matches!(e, Event::Keyboard(_)).then_some(())
        });
    }
}

/// The window's run: each step waits for the session's event that the window then shows.
fn child() -> ! {
    // a panic on any thread, the session's included, ends the run, so the parent sees it fail
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(101);
    }));
    let world = World::new(hold);
    world.systemd.set_journal(&["kanata[1]: error in config"]);
    // kanata's own config, which the checks page notices and offers to make a preset of (#66)
    let config_dir = world.dirs().kanata_config;
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(
        config_dir.join("kanata.kbd"),
        kanata_gui_core::text_preset::STARTER,
    )
    .unwrap();
    let mut window = Window::open(&world);
    // why: a page or dialog that fades keeps the old one on screen for a while; the steps check what is shown at once
    gtk::Settings::default()
        .expect("GTK's settings once the window is open")
        .set_gtk_enable_animations(false);

    // start-up: kanata is not there, and the window opens on the checks, since the layout is not picked yet
    window.state("the first state", |s| s.unit == Unit::NotInstalled);
    window.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    window.until("the notice of the kanata found", |e| {
        matches!(e, Event::Installation(Some(_))).then_some(())
    });
    assert!(
        window.app.shown("kanataState"),
        "kanata's state is not in the top bar"
    );

    first_run::run(&mut window);
    every_layout(&mut window);

    // a preset that remaps a key, running: the remapped key drawn as such
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    Store::open(&world.dirs().config)
        .and_then(|store| store.save("caps", &preset))
        .expect("the preset is saved");
    window.press("win.start-kanata");
    window.state("kanata running", |s| {
        s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
    });
    window.until("the preset's keyboard", |e| {
        matches!(e, Event::Keyboard(view) if view.layer.is_some()).then_some(())
    });
    window.named("the keyboard page");
    window.press("win.stop-kanata");
    window.state("kanata stopped", |s| s.unit == Unit::Stopped);

    journal_and_diagnostics(&mut window, &world);
    settings::run(&mut window, &world);
    about(&window);
    setup::run(&mut window);

    world.systemd.set_crashing(false);
    window.press("keyboard");
    window.press("win.start-kanata");
    window.state("kanata running again", |s| s.unit == Unit::Running);

    presets::run(&mut window);
    preset_settings::run(&mut window);
    keyboard::run(&mut window);

    // Quit with a change that is not applied asks first (keyboard::run leaves one)
    window.press("app.quit");
    window.until("the Quit question", |e| {
        matches!(
            e,
            Event::Window(Order::ConfirmQuit(QuitNote::UnappliedChanges))
        )
        .then_some(())
    });
    window.named("the Quit question");
    window.answer("quit");
    let Window { app, seen, next } = window;
    let code = app.exec();
    assert!(
        seen.borrow()[next..]
            .iter()
            .any(|e| matches!(e, Event::Window(Order::Quit { code: 0 }))),
        "the main loop ended without the order to quit"
    );
    std::process::exit(code)
}
