//! The smoke test of the KDE frontend: the window's QML, run offscreen on the session's fakes through what a user meets
//! (kanata not there, the notice of a kanata used in place of the bundled one, the first-run checks with the layout picked
//! there, every physical layout drawn, kanata running and stopped, a start that fails and a unit that failed with its
//! journal, the settings page with a port set, put back and refused, the Presets page with a new preset shown and one made
//! from a template, the About page, the Quit question), logs no warning but the documented upstream ones on [`KNOWN`], and quits through [`App::exec`] as `main` does,
//! with exit code 0. The logic is the session's and the headless scenario's (docs/testing.md); this proves that the QML
//! loads and binds.
//!
//! It starts itself again as a child with `QT_QPA_PLATFORM=offscreen` and a desktop's threaded render loop, which runs
//! the window on its main thread and presses the window's actions by their `objectName`; then it reads what Qt logged on
//! the child's stderr, each message headed by [`MARK`] (`QT_MESSAGE_PATTERN`).

// why: the helpers below fail the test the way a #[test] does (clippy holds unwrap, expect and panic to that)
#![cfg(test)]

use std::cell::RefCell;
use std::io::Read as _;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kanata_gui_core::kanata::locate::{BundledProblem, Located};
use kanata_gui_core::layout::LayoutId;
use kanata_gui_core::preset::{Action, Preset};
use kanata_gui_core::store::Store;
use kanata_gui_core::templates::Template;
use kanata_gui_core::text;
use kanata_gui_kde::App;
use kanata_gui_session::fake::{World, hold};
use kanata_gui_session::{
    Answered, DefcfgOptions, Event, InstanceId, KanataState, Link, Order, QuitNote, RawOption,
    Recording, Settings, ShortcutAction, ShortcutsState, TapHoldTimings, Unit, Verdict,
};

/// Set in the child's environment: run the window.
const CHILD: &str = "KANATA_GUI_SMOKE_CHILD";
/// What heads each message Qt logs in the child.
const MARK: &str = "qt-log";
/// A guard against a hang, never the rule under test: far longer than a loaded machine needs.
const WAIT: Duration = Duration::from_secs(60);
/// The same guard on the whole child, its teardown included.
const CHILD_WAIT: Duration = Duration::from_secs(180);
/// How long the window runs after a step, for the bindings, the layouts and the page transitions it starts.
const SETTLE: Duration = Duration::from_millis(150);

/// Warnings that are not the app's, each as the parts a message holds and why it is not ours: Kirigami's own, on a
/// window that uses it as documented, and the offscreen platform's. Only warnings can match this list; critical/fatal
/// messages always fail. Exceptions are reported, and strict mode (`KANATA_GUI_SMOKE_STRICT_WARNINGS=1`) also fails them.
/// The parts leave out line numbers, which move with Kirigami's version.
const KNOWN: &[(&[&str], &str)] = &[
    (
        &["QML KeyboardPage: Created graphical object was not placed in the graphics scene."],
        "the page is the app's, the warning PageRow's: pageStack.push(component) has Kirigami create the page with a \
         parent that is not an Item and only then place it, the documented way to push a page",
    ),
    (
        &["QML SetupPage: Created graphical object was not placed in the graphics scene."],
        "as the Keyboard page: PageRow's",
    ),
    (
        &["QML AboutPage: Created graphical object was not placed in the graphics scene."],
        "as the Keyboard page: PageRow's",
    ),
    (
        &["QML SettingsPage: Created graphical object was not placed in the graphics scene."],
        "as the Keyboard page: PageRow's",
    ),
    (
        &["QML PresetsPage: Created graphical object was not placed in the graphics scene."],
        "as the Keyboard page: PageRow's",
    ),
    (
        &["QML PresetSettingsPage: Created graphical object was not placed in the graphics scene."],
        "as the Keyboard page: PageRow's",
    ),
    (
        &[
            "qrc:/qt/qml/org/kde/union/ItemDelegate.qml:35:51",
            "Unable to assign [undefined] to bool",
        ],
        "Union 6.8.4's own inside-table hint returns undefined outside a TableView; upstream now coalesces to false",
    ),
    (
        &["This plugin does not support raise()"],
        "the offscreen platform the test runs on has no window stacking; the window raises itself when the session says to show",
    ),
    (
        &[
            "kirigami/templates/Avatar.qml",
            "Unable to assign double to QSizeF",
        ],
        "Kirigami's Avatar assigns a number to its image's sourceSize (AboutPage's authors)",
    ),
    (
        &[
            "Could not find any constructor for value type QQmlSizeFValueType to call with value QVariant(double, ",
        ],
        "the same assignment of Avatar's, as the QML engine reports it",
    ),
    (
        &[
            "kirigami/AboutItem.qml",
            "Binding loop detected for property \"implicitHeight\"",
        ],
        "AboutItem's licence sheet sizes itself from its own content",
    ),
    (
        &[
            "kirigami/templates/OverlaySheet.qml",
            "Binding loop detected for property \"shortHeaderMargins\"",
        ],
        "OverlaySheet's header button, in AboutItem's licence sheet",
    ),
    (
        &[
            "kirigami/AboutItem.qml",
            "TypeError: Cannot read property 'height' of null",
        ],
        "AboutItem's licence sheet reads its header before it has one",
    ),
];

const KEY_CAPSLOCK: u16 = 58;
const KEY_ESC: u16 = 1;

fn main() -> ExitCode {
    if std::env::var_os(CHILD).is_some() {
        child();
    }
    parent()
}

/// Runs the child and fails on a warning it logged that is not on [`KNOWN`].
fn parent() -> ExitCode {
    check_warning_policy();
    let exe = std::env::current_exe().expect("the test's own path");
    let mut command = Command::new(exe);
    if let Ok(style) = std::env::var("KANATA_GUI_SMOKE_STYLE") {
        // Union\'s Plasma platform plugin supports offscreen only with a KDE session name.
        if style == "org.kde.union" {
            command.env("XDG_CURRENT_DESKTOP", "KDE");
        }
        command.env("QT_QUICK_CONTROLS_STYLE", style);
    } else {
        command.env_remove("QT_QUICK_CONTROLS_STYLE");
    }
    let mut child = command
        .env(CHILD, "1")
        .env("QT_QPA_PLATFORM", "offscreen")
        // why: the render loop of a desktop session, whose thread outlives an exit that leaves the window alive (#158);
        // offscreen picks the basic loop, which has none
        .env("QSG_RENDER_LOOP", "threaded")
        // why: without it Qt logs to the journal, not stderr, when stderr is not a terminal
        .env("QT_FORCE_STDERR_LOGGING", "1")
        .env(
            "QT_MESSAGE_PATTERN",
            format!("{MARK} %{{type}}: %{{if-category}}%{{category}}: %{{endif}}%{{message}}"),
        )
        // why: a developer's own settings would hide warnings or change what is drawn
        .env_remove("QT_LOGGING_RULES")
        .env_remove("QT_FATAL_WARNINGS")
        .env_remove("QT_QPA_PLATFORMTHEME")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the child starts");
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
    let strict = std::env::var("KANATA_GUI_SMOKE_STRICT_WARNINGS").is_ok_and(|value| value == "1");
    let unexpected = unexpected(&stderr, strict);
    if unexpected.is_empty() {
        println!("smoke: the window ran ({status}) with no unexpected warning");
        return ExitCode::SUCCESS;
    }
    eprintln!("smoke: {} unexpected log messages:", unexpected.len());
    for message in unexpected {
        eprintln!("{message}");
    }
    ExitCode::FAILURE
}

/// The messages in `stderr` that fail the test: every one but Qt's debug and info and the known warnings. A line that
/// does not start with [`MARK`] goes on the message before it, or is a message of its own (output that is not Qt's).
fn unexpected(stderr: &str, strict: bool) -> Vec<String> {
    let mut messages: Vec<String> = Vec::new();
    // the app's own log (kanata_gui_core::log) shares stderr: a line of its levels is no message of Qt's
    let own = ["ERROR ", "WARN ", "INFO ", "DEBUG "];
    for line in stderr
        .lines()
        .filter(|line| !own.iter().any(|level| line.starts_with(level)))
    {
        match messages.last_mut() {
            Some(last) if !line.starts_with(MARK) => {
                last.push('\n');
                last.push_str(line);
            }
            _ => messages.push(line.to_owned()),
        }
    }
    let quiet = [format!("{MARK} debug: "), format!("{MARK} info: ")];
    messages
        .into_iter()
        .filter(|m| !quiet.iter().any(|q| m.starts_with(q.as_str())))
        .filter(|m| {
            if !strict && let Some(reason) = known_warning(m) {
                eprintln!("smoke: documented upstream warning ({reason}): {m}");
                return false;
            }
            true
        })
        .collect()
}

/// Never let a critical/fatal message match a documented warning, even if its text is identical.
fn known_warning(message: &str) -> Option<&'static str> {
    let warning = format!("{MARK} warning: ");
    if !message.starts_with(&warning) {
        return None;
    }
    KNOWN
        .iter()
        .find(|(parts, _)| parts.iter().all(|part| message.contains(part)))
        .map(|(_, reason)| *reason)
}

/// The policy is itself checked before the actual GUI test.
fn check_warning_policy() {
    let known = format!("{MARK} warning: This plugin does not support raise()");
    assert!(known_warning(&known).is_some());
    assert_eq!(unexpected(&known, true), [known]);
    for severity in ["warning", "critical", "fatal"] {
        let unknown = format!("{MARK} {severity}: a new unexpected problem");
        assert_eq!(unexpected(&unknown, false), [unknown]);
    }
    let critical = format!("{MARK} critical: This plugin does not support raise()");
    assert_eq!(unexpected(&critical, false), [critical]);
    assert_eq!(
        unexpected(&format!("{MARK} info: harmless"), true),
        [] as [String; 0]
    );
}

/// The window on its fakes, and the session's events as its bridges got them.
struct Window {
    app: App,
    seen: Rc<RefCell<Vec<Event>>>,
    /// Where [`Window::until`] looks next in `seen`.
    next: usize,
}

impl Window {
    fn open(world: &World) -> Self {
        // the bundled kanata is missing and the one the world has is used in its place: the header's notice shows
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
        let app = App::new(parts);
        assert!(app.loaded(), "the window's QML did not load");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        app.listen(move |event| {
            log.borrow_mut().push(event.clone());
            true
        });
        Self { app, seen, next: 0 }
    }

    /// Runs the window until an event `wanted` takes, after the one the last call found.
    fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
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

    fn state(&mut self, what: &str, wanted: impl Fn(&KanataState) -> bool) -> KanataState {
        self.until(what, |event| match event {
            Event::Kanata(state) if !state.busy && wanted(state) => Some(state.clone()),
            _ => None,
        })
    }

    /// Runs the window for [`SETTLE`].
    fn settle(&self) {
        let end = Instant::now() + SETTLE;
        while Instant::now() < end {
            self.app.process_events();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Fails on a visible control of the window that a screen reader would find without a name (#39).
    fn named(&self, at: &str) {
        let unnamed = self.app.unnamed_controls();
        assert!(
            unnamed.is_empty(),
            "on {at}, controls without a name: {unnamed:#?}"
        );
    }

    /// Opens the key edit panel with the keyboard alone: Tab until a key of the keyboard view has the focus, then Enter.
    fn open_panel(&mut self) {
        const KEY_TAB: i32 = 0x0100_0001;
        const KEY_RETURN: i32 = 0x0100_0004;
        for _ in 0..200 {
            if self.app.focused() == "keycap" {
                break;
            }
            assert!(self.app.press_key(KEY_TAB), "the window takes no key");
            self.settle();
        }
        assert_eq!(self.app.focused(), "keycap", "Tab reaches no key");
        assert!(self.app.press_key(KEY_RETURN));
        self.settle();
        assert!(self.app.shown("keyPanel"), "Enter opens no panel");
        self.named("the key edit panel");
    }

    /// Opens the panel, chooses the action `kind` (the panel's name of it), which is set at once, and closes it.
    fn edit_key(&mut self, kind: &str) {
        self.open_panel();
        self.choose_kind(kind);
        self.press("keyPanelClose");
        self.wait_closed();
    }

    /// The output key (#278): a search finds a media key, picking it makes the change, and the reset takes it back.
    fn pick_a_key(&mut self) {
        self.open_panel();
        assert!(self.app.enter("keySearch", "volume"));
        self.settle();
        self.named("the keys a search finds");
        self.press("keyFound0");
        self.until("the unapplied change", |e| {
            matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
        });
        assert!(self.app.enter("keySearch", ""));
        self.settle();
        self.press("keyChoice0");
        self.named("the keys to pick from");
        self.press("keyReset");
        self.until("no change", |e| {
            matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
        });
        self.press("keyPanelClose");
        self.wait_closed();
    }

    /// Opens the panel on a tap-hold (#33), whose fields are all named for a screen reader, and leaves it with Esc: with
    /// no tap key picked the panel says what it needs.
    fn look_at_tap_hold(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        self.open_panel();
        self.choose_kind("TapHold");
        self.named("the tap-hold panel");
        assert!(
            self.app.shown("keyMissing"),
            "a tap-hold with no tap key is not told to need more"
        );
        // Complete the choice while the panel is still open: the new pending banner reflows both the editor and page.
        // This is the exact Union layout regression, which previously hung after pick_choice returned.
        self.press("keyChoice0");
        self.until("the complete tap-hold change", |e| {
            matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
        });
        assert!(!self.app.shown("keyMissing"));
        self.named("the completed tap-hold panel and pending banner");
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
        self.press("discardChanges");
        self.until("the tap-hold change discarded", |e| {
            matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
        });
    }

    /// Opens the panel on a macro (#35), whose steps and fields are all named for a screen reader, and leaves it with Esc:
    /// with no step the panel says what it needs, and with a delay added there is a step to move, change and remove.
    fn look_at_macro(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        self.open_panel();
        self.choose_kind("Macro");
        self.named("the macro panel");
        assert!(
            self.app.shown("keyMissing"),
            "a macro with no step is not told to need more"
        );
        // the panel's own button, not the closed copy of an older page's, which is not enabled while its panel is shut
        self.press("macroAddDelay");
        self.press("macroAddDelay");
        self.named("the macro panel with steps");
        for name in [
            "macroStepChange0",
            "macroStepUp1",
            "macroStepDown0",
            "macroStepRemove1",
        ] {
            self.press(name);
        }
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
    }

    /// Records a macro's steps (#69): kanata, running, stops while the keys are read, the note that says so is named for a
    /// screen reader, and kanata runs again when the recording ends.
    fn record_macro(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        self.open_panel();
        self.choose_kind("Macro");
        self.press("macroRecord");
        self.until("the recording", |e| {
            matches!(e, Event::Recording(Recording::On)).then_some(())
        });
        self.settle();
        self.named("the macro panel recording");
        self.press("macroRecord");
        self.until("the recording's end", |e| {
            matches!(e, Event::Recording(Recording::Off)).then_some(())
        });
        self.state("kanata running after the recording", |s| {
            s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
        });
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
    }

    /// Opens the panel on a one-shot (#34), whose fields are all named for a screen reader, and leaves it with Esc.
    fn look_at_one_shot(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        self.open_panel();
        self.choose_kind("OneShot");
        self.named("the one-shot panel");
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
    }

    /// Opens the panel on a tap-dance and on a caps-word (#71), whose fields are all named for a screen reader, and leaves
    /// each with Esc: a tap-dance with no steps says what it needs.
    fn look_at_tap_dance_and_caps_word(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        self.open_panel();
        self.choose_kind("TapDance");
        self.named("the tap-dance panel");
        assert!(
            self.app.shown("keyMissing"),
            "a tap-dance with no step is not told to need more"
        );
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
        self.open_panel();
        self.choose_kind("CapsWord");
        self.named("the caps-word panel");
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
    }

    /// Opens the panel on a Unicode character (#41) and on each mouse action (#42), whose fields are all named for a screen
    /// reader, and leaves it with Esc.
    fn look_at_unicode_and_mouse(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        self.open_panel();
        for kind in ["Unicode", "MouseButton", "MouseWheel", "MouseMove"] {
            self.choose_kind(kind);
            self.named(&format!("the {kind} panel"));
        }
        assert!(self.app.press_key(KEY_ESCAPE));
        self.wait_closed();
        // a mouse button needs nothing more, so it is set
        self.edit_key("MouseButton");
    }

    /// Adds a chord (#43) with the keyboard alone: its first two keys picked by Enter on a key and on the one right of it,
    /// then its action set in the panel; the chord's row in the list and the panel are named for a screen reader.
    fn add_chord(&mut self) {
        const KEY_TAB: i32 = 0x0100_0001;
        const KEY_RETURN: i32 = 0x0100_0004;
        const KEY_RIGHT: i32 = 0x0100_0014;
        self.press("addChord");
        self.named("the chord's keys being picked");
        for _ in 0..200 {
            if self.app.focused() == "keycap" {
                break;
            }
            assert!(self.app.press_key(KEY_TAB), "the window takes no key");
            self.settle();
        }
        assert_eq!(self.app.focused(), "keycap", "Tab reaches no key");
        assert!(self.app.press_key(KEY_RETURN));
        self.settle();
        assert!(self.app.press_key(KEY_RIGHT));
        self.settle();
        assert!(self.app.press_key(KEY_RETURN));
        self.settle();
        assert!(!self.app.shown("keyPanel"), "a picked key opens the panel");
        self.press("chordPickDone");
        assert!(self.app.shown("keyPanel"), "the chord's keys open no panel");
        self.named("the chord panel");
        self.choose_kind("Disable");
        self.press("keyEditApply");
        self.wait_closed();
        self.until("the chord", |e| {
            matches!(e, Event::Keyboard(view) if !view.chords.is_empty()).then_some(())
        });
        self.settle();
        self.named("the chords' list");
    }

    /// Adds a leader sequence (#70) with the keyboard alone: one key picked by Enter, then its action set in the panel;
    /// the sequence's row and the warning that no key is the leader key are named for a screen reader.
    fn add_sequence(&mut self) {
        const KEY_TAB: i32 = 0x0100_0001;
        const KEY_RETURN: i32 = 0x0100_0004;
        self.press("addSequence");
        self.named("the sequence's keys being picked");
        for _ in 0..200 {
            if self.app.focused() == "keycap" {
                break;
            }
            assert!(self.app.press_key(KEY_TAB), "the window takes no key");
            self.settle();
        }
        assert_eq!(self.app.focused(), "keycap", "Tab reaches no key");
        assert!(self.app.press_key(KEY_RETURN));
        self.settle();
        self.press("chordPickDone");
        assert!(
            self.app.shown("keyPanel"),
            "the sequence's keys open no panel"
        );
        self.named("the sequence panel");
        self.choose_kind("Disable");
        self.press("keyEditApply");
        self.wait_closed();
        self.until("the sequence", |e| {
            matches!(e, Event::Keyboard(view) if !view.sequences.is_empty()).then_some(())
        });
        self.settle();
        self.named("the sequences' list");
    }

    /// The templates (#36): the dialog the action opens lists each one with its line, and a choice makes the preset, shown on
    /// the list under the template's name.
    fn new_from_template(&mut self) {
        self.press("newFromTemplate");
        assert!(
            self.app.shown("templateDialog"),
            "the action opens no dialog"
        );
        self.named("the templates dialog");
        self.press("template1");
        let name = text::english(&Template::HomeRowMods.name());
        self.until("the preset from the template", |e| {
            matches!(e, Event::Presets(l) if l.get(&name).is_some()).then_some(())
        });
        let end = Instant::now() + WAIT;
        while self.app.shown("templateDialog") {
            assert!(Instant::now() < end, "the dialog stays open");
            self.settle();
        }
    }

    /// The keyboard import (#46): the settings page has the layout picker and the button that opens the import dialog,
    /// which Escape closes.
    fn keyboard_import(&mut self) {
        const KEY_ESCAPE: i32 = 0x0100_0000;
        assert!(
            self.app.shown("layoutPicker"),
            "the settings page has no layout picker"
        );
        self.press("importKeyboard");
        assert!(
            self.app.shown("geometryImportDialog"),
            "the button opens no dialog"
        );
        self.named("the keyboard import dialog");
        assert!(self.app.press_key(KEY_ESCAPE));
        let end = Instant::now() + WAIT;
        while self.app.shown("geometryImportDialog") {
            assert!(Instant::now() < end, "the dialog stays open");
            self.settle();
        }
    }

    /// Runs the window until the panel is closed.
    fn wait_closed(&self) {
        // the panel closes after its exit transition
        let end = Instant::now() + WAIT;
        while self.app.shown("keyPanel") {
            assert!(Instant::now() < end, "the panel stays open");
            self.settle();
        }
    }

    /// Chooses the action `kind` in the key edit panel's list and lets the window run.
    fn choose_kind(&self, kind: &str) {
        assert!(
            self.app.choose("keyKind", kind),
            "the panel offers no action {kind}"
        );
        self.settle();
    }

    /// Triggers the window's action named `name`, as a click does, and lets the window run.
    fn press(&self, name: &str) {
        assert!(
            self.app.trigger(name),
            "the window has no enabled action {name}"
        );
        self.settle();
    }
}

/// The key edit panel opened on a focused key with the keyboard only, its key disabled, applied on trial and kept; reset,
/// then discarded; reset again and left unapplied, which the Quit question then names.
fn changes(window: &mut Window) {
    // the caps preset that ran is an app preset, so its keys can be changed
    layer_tabs(window);
    window.pick_a_key();
    window.look_at_tap_hold();
    window.look_at_tap_hold();
    window.look_at_macro();
    window.record_macro();
    window.look_at_one_shot();
    window.look_at_tap_dance_and_caps_word();
    window.look_at_unicode_and_mouse();
    window.add_chord();
    window.add_sequence();
    // The chord and sequence already made the preset dirty. Start the key test from a clean preset.
    window.press("discardChanges");
    window.until("the original preset", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });
    window.edit_key("Disable");
    window.until("the unapplied change", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.named("the unapplied change");
    window.press("applyChanges");
    window.until("the countdown", |e| {
        matches!(e, Event::Changes(c) if c.offers_keep()).then_some(())
    });
    window.named("the change on trial");
    window.press("keepChanges");
    window.until("the answer", |e| {
        matches!(e, Event::Answered(Answered::Kept)).then_some(())
    });
    window.edit_key("Reset");
    window.until("the unapplied change", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.press("discardChanges");
    window.until("no change", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });

    // Quit with a change that is not applied asks first
    window.edit_key("Reset");
    window.until("the unapplied change", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.press("quit");
    window.until("the Quit question", |e| {
        matches!(
            e,
            Event::Window(Order::ConfirmQuit(QuitNote::UnappliedChanges))
        )
        .then_some(())
    });
    window.named("the Quit question");
}

/// The layer tabs remain selectable when their dynamic model changes; discarding restores the original model.
fn layer_tabs(window: &mut Window) {
    window.press("addLayer");
    assert!(window.app.enter("layerNameField", "QA layer"));
    window.press("layerNameOk");
    window.until("the new layer", |e| {
        matches!(e, Event::Keyboard(view) if view.layer.as_deref() == Some("QA layer"))
            .then_some(())
    });
    window.named("the new layer tabs");
    window.press("layerTab0");
    window.until("the first layer", |e| {
        matches!(e, Event::Keyboard(view) if view.layers.first().is_some_and(|tab| tab.shown))
            .then_some(())
    });
    window.press("layerTab1");
    window.until("the second layer", |e| {
        matches!(e, Event::Keyboard(view) if view.layer.as_deref() == Some("QA layer"))
            .then_some(())
    });
    window.press("discardChanges");
    window.until("the original layer model", |e| {
        matches!(e, Event::Keyboard(view) if view.layers.len() == 1 && view.layers.first().is_some_and(|tab| tab.shown))
            .then_some(())
    });
    window.named("the restored layer tabs");
}

/// The Presets page: a preset made from a template, a new preset made from its action, shown in place of the active one
/// and the active one shown again, both marks on the page.
fn presets_page(window: &mut Window) {
    window.press("presets");
    // the list sent last, which may have come long before the page
    let active = window
        .seen
        .borrow()
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::Presets(list) => list.active().map(str::to_owned),
            _ => None,
        })
        .expect("an active preset");
    window.named("the presets page");
    window.new_from_template();
    window.press("newPreset");
    window.until("the new preset", |e| {
        matches!(e, Event::Presets(l) if l.get("New preset").is_some()).then_some(())
    });
    window
        .app
        .session(|session| session.select_preset("New preset".to_owned()));
    window.until("the new preset shown", |e| {
        matches!(e, Event::Presets(l) if l.selected() == Some("New preset")).then_some(())
    });
    window.named("the presets page with the shown preset");
    window
        .app
        .session(|session| session.select_preset(active.clone()));
    window.until("the active preset shown again", |e| {
        matches!(e, Event::Presets(l) if l.selected() == Some(active.as_str())).then_some(())
    });
    // the new preset run on trial and kept, then the first one again
    for name in ["New preset", active.as_str()] {
        window
            .app
            .session(|session| session.switch_preset(name.to_owned()));
        window.until("the switch", |e| {
            matches!(e, Event::Applied(Ok(_))).then_some(())
        });
        window.until("the countdown", |e| {
            matches!(e, Event::Changes(c) if c.offers_keep()).then_some(())
        });
        window
            .app
            .session(kanata_gui_session::Session::keep_changes);
        window.until("the switch kept", |e| {
            matches!(e, Event::Answered(Answered::Kept)).then_some(())
        });
    }
    window.until("the first preset active again", |e| {
        matches!(e, Event::Presets(l) if l.active() == Some(active.as_str()) && !l.locked)
            .then_some(())
    });
    text_editor(window);
    convert_text_preset(window);
    // a preset imported from a file, then the same file again, whose name is taken: the page asks for another
    let stem = format!("kanata-gui-smoke-import-{}", std::process::id());
    let file = std::env::temp_dir().join(format!("{stem}.json"));
    std::fs::write(
        &file,
        kanata_gui_core::transfer::to_json(&Preset::new(LayoutId::Ansi)).unwrap(),
    )
    .unwrap();
    let again = file.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the imported preset", |e| {
        matches!(e, Event::PresetImported(name) if *name == stem).then_some(())
    });
    window.until("the imported preset listed", |e| {
        matches!(e, Event::Presets(l) if l.get(&stem).is_some()).then_some(())
    });
    let again = file.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the name clash", |e| {
        matches!(e, Event::ImportClash(c) if c.suggested == format!("{stem} 2")).then_some(())
    });
    window.named("the presets page with an imported preset and the name question");
    std::fs::remove_file(&file).unwrap();
    // a .kbd imported as a text preset (#66)
    let kbd_stem = format!("kanata-gui-smoke-kbd-{}", std::process::id());
    let kbd = std::env::temp_dir().join(format!("{kbd_stem}.kbd"));
    std::fs::write(&kbd, kanata_gui_core::text_preset::STARTER).unwrap();
    let again = kbd.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the imported config", |e| {
        matches!(e, Event::PresetImported(name) if *name == kbd_stem).then_some(())
    });
    window.until("the imported config listed", |e| {
        matches!(e, Event::Presets(l) if l.get(&kbd_stem).is_some()).then_some(())
    });
    std::fs::remove_file(&kbd).unwrap();
    window.press("keyboard");
}

/// The preset settings page (#31): its keyboards listed with a screen reader's names, a keyboard left alone, the tap-hold
/// timings and `process-unmapped-keys` changed, then applied on trial and kept, and a change discarded.
fn preset_settings_page(window: &mut Window) {
    window.press("presetSettings");
    // the settings sent last, which may have come long before the page
    let view = window
        .seen
        .borrow()
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::PresetSettings(Some(view)) => Some((**view).clone()),
            _ => None,
        })
        .expect("the settings of an app preset");
    assert!(!view.keyboards.is_empty(), "the fake machine has keyboards");
    window.named("the preset settings page");
    window.press("refreshKeyboards");
    let name = view.keyboards[0].name.clone();
    // the session may tell the changes before the settings, so both are looked for from here
    let mark = window.next;
    window.app.session(|session| {
        session.exclude_keyboard(name.clone(), true);
        session.set_unmapped_keys(true);
        session.set_tap_hold_timings(TapHoldTimings {
            tap_timeout: 150,
            hold_timeout: 250,
        });
        session.set_one_shot_timeout(900);
    });
    window.until("the settings changed", |e| {
        matches!(e, Event::PresetSettings(Some(v))
            if v.process_unmapped_keys && v.tap_hold.hold_timeout == 250 && v.one_shot_timeout == 900 && v.keyboards.iter().any(|k| k.name == name && k.excluded))
        .then_some(())
    });
    window.next = mark;
    window.until("the unapplied change", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.named("the preset settings page with changes");
    window.press("applyChanges");
    window.until("the countdown", |e| {
        matches!(e, Event::Changes(c) if c.offers_keep()).then_some(())
    });
    window.named("the preset settings page with a change on trial");
    window.press("keepChanges");
    window.until("the answer", |e| {
        matches!(e, Event::Answered(Answered::Kept)).then_some(())
    });
    // a change dropped with Discard
    window
        .app
        .session(|session| session.exclude_keyboard(name.clone(), false));
    window.until("the keyboard back", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.press("discardChanges");
    window.until("no change", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });
    window.named("the preset settings page without changes");
    // the other options (#48) drawn on the page: a control of each and the raw list, dropped with Discard
    let mark = window.next;
    window.app.session(|session| {
        session.set_defcfg_options(DefcfgOptions {
            block_unmapped_keys: true,
            rapid_event_delay: 12,
            raw: vec![RawOption {
                name: "log-layer-changes".to_owned(),
                value: "no".to_owned(),
            }],
            ..DefcfgOptions::default()
        });
    });
    window.until("the other options", |e| {
        matches!(e, Event::PresetSettings(Some(v)) if v.defcfg.rapid_event_delay == 12 && v.defcfg.raw.len() == 1)
            .then_some(())
    });
    window.named("the preset settings page with the other options");
    // a check box of the new section and the raw list's Set button, pressed as a click would
    window.press("continueNoDevs");
    window.until("the box checked", |e| {
        matches!(e, Event::PresetSettings(Some(v)) if v.defcfg.continue_if_no_devs_found)
            .then_some(())
    });
    window.press("setRawOptions");
    // the session may tell the changes before the settings, so they are looked for from the first one
    window.next = mark;
    window.until("the unapplied options", |e| {
        matches!(e, Event::Changes(c) if c.offers_apply()).then_some(())
    });
    window.press("discardChanges");
    window.until("the options dropped", |e| {
        matches!(e, Event::Changes(c) if c.editable && !c.unapplied).then_some(())
    });
    window.press("keyboard");
}

/// The text editor (#29): a new text preset opened in the editor, kanata's answer to its text, the text saved, and the
/// editor closed with Esc.
fn text_editor(window: &mut Window) {
    const KEY_ESCAPE: i32 = 0x0100_0000;
    window.press("newTextPreset");
    window.until("the new text preset", |e| {
        matches!(e, Event::Presets(l) if l.get("New text preset").is_some()).then_some(())
    });
    // Edit text is in the menu of each text preset's row, and the imported config has one too
    window
        .app
        .session(|session| session.open_text("New text preset".to_owned()));
    window.until("the text", |e| {
        matches!(e, Event::TextOpened(o) if o.name == "New text preset").then_some(())
    });
    assert!(
        window.app.shown("textEditorDialog"),
        "the editor is not open"
    );
    window.named("the text editor");
    window.press("textCheck");
    window.until("kanata's answer", |e| {
        matches!(e, Event::TextChecked(c) if c.verdict == Verdict::Valid).then_some(())
    });
    window.named("the text editor with kanata's answer");
    window.press("textSave");
    window.until("the text saved", |e| {
        matches!(e, Event::TextSaved(name) if name == "New text preset").then_some(())
    });
    assert!(window.app.press_key(KEY_ESCAPE));
    let end = Instant::now() + WAIT;
    while window.app.shown("textEditorDialog") {
        assert!(Instant::now() < end, "the editor stays open");
        window.settle();
    }
}

/// A text preset converted to an app preset (#47): the row's menu asks, the question's action converts, and a text the model
/// cannot hold lists what blocks it in a dialog of its own.
fn convert_text_preset(window: &mut Window) {
    const KEY_ESCAPE: i32 = 0x0100_0000;
    window.press("presetMenu:New text preset");
    window.named("the menu of a preset's row");
    window.press("convertText");
    assert!(
        window.app.shown("convertDialog"),
        "the menu opens no question"
    );
    window.named("the convert question");
    window.press("convertConfirmed");
    let converted = window.until("the conversion", |e| match e {
        Event::PresetConverted { from, name } if *name == format!("{from} 2") => Some(name.clone()),
        _ => None,
    });
    window.until("the converted preset listed", |e| {
        matches!(e, Event::Presets(l) if l.get(&converted).is_some()).then_some(())
    });
    // a text with an action the model lacks: the session says why, and the dialog shows it
    let stem = format!("kanata-gui-smoke-blocked-{}", std::process::id());
    let file = std::env::temp_dir().join(format!("{stem}.kbd"));
    std::fs::write(
        &file,
        "(defsrc a)\n(deflayer base (tap-dance-eager 200 (a b)))\n",
    )
    .unwrap();
    let again = file.clone();
    window.app.session(|session| session.import_preset(again));
    window.until("the blocked text imported", |e| {
        matches!(e, Event::PresetImported(name) if *name == stem).then_some(())
    });
    std::fs::remove_file(&file).unwrap();
    let blocked = stem.clone();
    window
        .app
        .session(|session| session.convert_preset(blocked));
    window.until("the refusal", |e| {
        matches!(e, Event::ConvertRefused(r) if r.name == stem && !r.reasons.is_empty())
            .then_some(())
    });
    window.settle();
    assert!(
        window.app.shown("convertRefusedDialog"),
        "the refusal opens no dialog"
    );
    window.named("the dialog of what blocks a conversion");
    assert!(window.app.press_key(KEY_ESCAPE));
    let end = Instant::now() + WAIT;
    while window.app.shown("convertRefusedDialog") {
        assert!(Instant::now() < end, "the dialog stays open");
        window.settle();
    }
}

/// kanata's own config, offered on the Setup page and made a text preset (#66). It is the first preset, so it is the active
/// one, which the text editor step below does not use.
fn first_run_import(window: &mut Window) {
    window.press("importFoundConfig");
    window.until("kanata's own config imported", |e| {
        matches!(e, Event::PresetImported(name) if *name == "kanata").then_some(())
    });
    window.named("the Setup page with kanata's config imported");
}

/// The settings page: a port set and back to the default, then one another program listens on, refused.
fn settings_page(window: &mut Window, world: &World) {
    window.press("settings");
    let free = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("a free port")
        .port();
    window.app.session(|session| session.set_port(Some(free)));
    window.until("the port set", |e| {
        matches!(e, Event::Settings(s) if s.port == Some(free)).then_some(())
    });
    window.named("the settings page");
    // the global shortcuts: one assigned and the others not, then a failure with its reason
    let assigned = ShortcutsState::Bound(vec![
        (ShortcutAction::Toggle, "Ctrl+Alt+K".to_owned()),
        (ShortcutAction::NextPreset, String::new()),
        (ShortcutAction::PreviousPreset, String::new()),
    ]);
    world.shortcuts.change(assigned.clone());
    window.until("the shortcuts", |e| {
        matches!(e, Event::Shortcuts(s) if *s == assigned).then_some(())
    });
    window.named("the settings page with shortcuts");
    world
        .shortcuts
        .change(ShortcutsState::Failed(text::Message::ShortcutsRefused));
    window.until("the shortcuts refused", |e| {
        matches!(e, Event::Shortcuts(ShortcutsState::Failed(_))).then_some(())
    });
    window.named("the settings page with the shortcuts refused");
    window.press("useDefaultPort");
    window.until("the default port", |e| {
        matches!(e, Event::Settings(s) if s.port.is_none()).then_some(())
    });
    window.app.session(|session| session.set_follow_layer(true));
    window.until("the follow setting", |e| {
        matches!(e, Event::Settings(s) if s.follow_layer).then_some(())
    });
    window.named("the settings page with the follow setting on");
    // a preset per keyboard (#45): a claimed keyboard's row shows its preset and port, then the keyboard is given back
    window
        .app
        .session(|session| session.claim_keyboard("Keychron K2".to_owned(), true));
    window.until("the keyboard's own kanata", |e| {
        matches!(e, Event::Keyboards(k) if !k.busy && k.rows.iter().any(|r| r.own.is_some()))
            .then_some(())
    });
    window.named("the settings page with a keyboard of its own");
    // the keyboard page's selector shows the keyboard's own kanata, then the default one again
    window.press("keyboard");
    window
        .app
        .session(|session| session.show_instance(InstanceId::Keyboard(1)));
    window.state("the keyboard's own kanata shown", |s| {
        s.shown == InstanceId::Keyboard(1)
    });
    window.named("the keyboard page showing a keyboard's own kanata");
    window
        .app
        .session(|session| session.show_instance(InstanceId::Default));
    window.state("the default kanata shown", |s| {
        s.shown == InstanceId::Default
    });
    window.press("settings");
    window
        .app
        .session(|session| session.claim_keyboard("Keychron K2".to_owned(), false));
    window.until("the keyboard given back", |e| {
        matches!(e, Event::Keyboards(k) if !k.busy && k.rows.iter().all(|r| r.own.is_none()))
            .then_some(())
    });
    window.keyboard_import();
    let taken = TcpListener::bind("127.0.0.1:0").expect("a port to hold");
    let port = taken.local_addr().expect("its address").port();
    window.app.session(|session| session.set_port(Some(port)));
    window.until("the refusal", |e| {
        matches!(e, Event::SettingsRefused(_)).then_some(())
    });
    drop(taken);
}

/// The Setup page: the undo's question, confirmed with the presets kept; our unit and the groups go.
fn undo_the_setup(window: &mut Window) {
    window.press("setup");
    window.named("the Setup page");
    window.press("undoSetup");
    window.named("the undo question");
    window.press("undoConfirmed");
    // the unit's state is told before the end of the undo
    window.state("kanata gone with its unit", |s| {
        s.unit == Unit::NotInstalled
    });
    let undone = window.until("the end of the undo", |e| match e {
        Event::Undone(undone) => Some(undone.clone()),
        _ => None,
    });
    assert!(undone.worked(), "the undo ended with {undone:?}");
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

/// The window's run: each step waits for the session's event that the QML then shows.
fn child() -> ! {
    // a panic on any thread, the session's included, ends the run, so the parent sees it fail
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        std::process::exit(101);
    }));
    let world = World::new(hold);
    world.systemd.set_journal(&["kanata[1]: error in config"]);
    // kanata's own config, which the Setup page notices and offers to make a preset of (#66)
    let config_dir = world.dirs().kanata_config;
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(
        config_dir.join("kanata.kbd"),
        kanata_gui_core::text_preset::STARTER,
    )
    .unwrap();
    let mut window = Window::open(&world);
    if let Ok(expected) = std::env::var("KANATA_GUI_SMOKE_EXPECT_STYLE") {
        assert_eq!(window.app.style_name(), expected);
    }

    // start-up: kanata is not there, and the window opens on the checks, since the layout is not picked yet
    window.state("the first state", |s| s.unit == Unit::NotInstalled);
    window.until("the window to show", |e| {
        matches!(e, Event::Window(Order::Show)).then_some(())
    });
    window.until("the notice of the kanata found", |e| {
        matches!(e, Event::Installation(Some(_))).then_some(())
    });

    // the checks: run again, the guessed layout kept, then on to the keyboard page
    window.named("the Setup page");
    window.press("checkAgain");
    window.until("the checks running again", |e| {
        matches!(e, Event::Checks(c) if c.busy).then_some(())
    });
    window.until("the checks run again", |e| {
        matches!(e, Event::Checks(c) if !c.busy).then_some(())
    });
    first_run_import(&mut window);
    window.press("useThisLayout");
    window.until("the checks passed", |e| {
        matches!(e, Event::Checks(c) if c.passed()).then_some(())
    });
    window.press("checksContinue");

    every_layout(&mut window);

    // a preset that remaps a key, running: the remapped key drawn as such
    let mut preset = Preset::new(LayoutId::Iso);
    preset.layers[0]
        .keys
        .insert(KEY_CAPSLOCK, Action::Key { code: KEY_ESC });
    Store::open(&world.dirs().config)
        .and_then(|store| store.save("caps", &preset))
        .expect("the preset is saved");
    window.press("start");
    window.state("kanata running", |s| {
        s.unit == Unit::Running && matches!(s.link, Link::Connected { .. })
    });
    window.until("the preset's keyboard", |e| {
        matches!(e, Event::Keyboard(view) if view.layer.is_some()).then_some(())
    });
    window.named("the keyboard page");

    window.press("stop");
    window.state("kanata stopped", |s| s.unit == Unit::Stopped);

    // a start that fails, then the unit failed after systemd's retries, with its journal
    world.systemd.set_crashing(true);
    window.press("start");
    window.until("the failed start", |e| {
        matches!(e, Event::Started(Err(_))).then_some(())
    });
    for _ in 0..4 {
        world.systemd.advance();
    }
    window.state("kanata failed", |s| matches!(s.unit, Unit::Failed { .. }));
    window.press("showJournal");
    window.named("the journal");

    // the report of a failed kanata, put on the clipboard from the Setup page's menu
    window.press("setup");
    window.press("copyDiagnostics");
    let report = window.until("the diagnostic report", |e| match e {
        Event::Diagnostics(text) => Some(text.clone()),
        _ => None,
    });
    assert!(report.contains("Unit: Failed"), "{report}");

    settings_page(&mut window, &world);

    // the pages of the drawer
    window.press("about");
    window.press("setup");
    window.press("keyboard");

    undo_the_setup(&mut window);
    window.press("keyboard");
    world.systemd.set_crashing(false);
    window.press("start");
    window.state("kanata running again", |s| s.unit == Unit::Running);

    presets_page(&mut window);
    preset_settings_page(&mut window);
    changes(&mut window);
    assert!(
        window.app.trigger("quitConfirmed"),
        "the window has no enabled action quitConfirmed"
    );
    let Window { app, seen, next } = window;
    let code = app.exec();
    assert!(
        seen.borrow()[next..]
            .iter()
            .any(|e| matches!(e, Event::Window(Order::Quit { code: 0 }))),
        "the event loop ended without the order to quit"
    );
    std::process::exit(code)
}
