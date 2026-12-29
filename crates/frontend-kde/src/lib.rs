//! The KDE frontend (ADR 0008): the window's QML, the bridges that convert the session's events for it and forward the
//! user's commands, and [`App`], which runs them. `main` runs it on the system's parts; the smoke test
//! (`tests/smoke.rs`) on the session's fakes.

use cxx::UniquePtr;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use kanata_gui_core::about;
use kanata_gui_core::service::Systemd;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, Parts};

mod changes;
mod checks;
mod chords;
mod claims;
mod geometry;
mod hub;
mod identity;
mod kanata;
mod key_edit;
mod keyboard;
mod layers;
mod platform;
mod preset_settings;
mod presets;
mod settings;
mod text;
mod undo;
mod words;

/// The KDE frontend's app id: its desktop file, metainfo and icon (ADR 0009).
pub const APP_ID: &str = "dev.marcosfarias.KanataGui.Kde";
const MAIN_QML: &str = "qrc:/qt/qml/dev/marcosfarias/kanatagui/qml/Main.qml";

/// The Qt application with the window's QML loaded. The first bridge the QML creates starts the session on the parts
/// [`App::new`] was given; the session says when the window shows.
pub struct App {
    // why: declared first, so it is dropped first: the engine goes before the application it runs in
    engine: UniquePtr<QQmlApplicationEngine>,
    app: UniquePtr<QApplication>,
}

impl App {
    /// Creates the application and loads the window's QML; the session starts on `parts`. One per process.
    pub fn new<S>(parts: Parts<S>) -> Self
    where
        S: Systemd + Send + Sync + 'static,
    {
        hub::prepare(parts);
        // why: a QApplication, not a QGuiApplication, so Plasma's platform theme picks the org.kde.desktop style (ADR 0008)
        let mut app = QApplication::new();
        if let Some(mut app) = app.as_mut() {
            app.as_mut()
                .set_application_name(&QString::from(about::NAME));
            app.as_mut().set_application_display_name(&QString::from(
                text::qt(&Message::AppTitle).as_str(),
            ));
            app.as_mut()
                .set_application_version(&QString::from(about::VERSION));
        }
        QGuiApplication::set_desktop_file_name(&QString::from(APP_ID));
        platform::choose_icon_theme();
        platform::keep_running_without_window();

        let mut engine = QQmlApplicationEngine::new();
        if let Some(mut engine) = engine.as_mut() {
            platform::choose_style(&engine);
            engine.as_mut().load(&QUrl::from(MAIN_QML));
        }
        Self { engine, app }
    }

    /// Whether the window's QML loaded: false after an error in it, which Qt has logged.
    pub fn loaded(&self) -> bool {
        self.engine.as_ref().is_some_and(platform::loaded)
    }

    /// The selected Qt Quick Controls style, for smoke tests and screenshots.
    #[must_use]
    pub fn style_name(&self) -> String {
        platform::current_style()
    }

    /// Runs the event loop until the app quits, then closes the window and the application; its exit code, for
    /// `std::process::exit`.
    pub fn exec(mut self) -> i32 {
        let code = self.app.as_mut().map_or(1, QApplication::exec);
        // why: Qt Quick's render thread draws the window until the engine is gone; a process that exits with it alive
        // crashes there as the exit handlers tear Qt down (#158)
        drop(self);
        code
    }

    /// Runs the events that are waiting, and returns.
    pub fn process_events(&self) {
        if let Some(app) = self.app.as_ref() {
            app.process_events();
        }
    }

    /// Triggers the action whose `objectName` is `name`, as a click on it would; false when the window has none or it is
    /// disabled.
    #[must_use]
    pub fn trigger(&self, name: &str) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| platform::trigger(engine, &QString::from(name)))
    }

    /// Picks the entry whose key is `key` in the visible list whose `objectName` is `name`, as the user does; false when there
    /// is none.
    #[must_use]
    pub fn choose(&self, name: &str, key: &str) -> bool {
        self.engine.as_ref().is_some_and(|engine| {
            platform::choose(engine, &QString::from(name), &QString::from(key))
        })
    }

    /// Puts `text` in the visible field whose `objectName` is `name`, in place of what it holds; false when there is none.
    #[must_use]
    pub fn enter(&self, name: &str, text: &str) -> bool {
        self.engine.as_ref().is_some_and(|engine| {
            platform::enter(engine, &QString::from(name), &QString::from(text))
        })
    }

    /// Presses and releases the key `key` (a `Qt::Key`) in the window, as the keyboard does; false without a window.
    #[must_use]
    pub fn press_key(&self, key: i32) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| platform::press_key(engine, key))
    }

    /// The `objectName` of the item with the keyboard focus, or of its nearest ancestor that has one; empty for none.
    #[must_use]
    pub fn focused(&self) -> String {
        self.engine
            .as_ref()
            .map_or_else(String::new, platform::focused)
    }

    /// Whether an object whose `objectName` is `name` is visible: an item, or a dialog that is open.
    #[must_use]
    pub fn shown(&self, name: &str) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| platform::shown(engine, &QString::from(name)))
    }

    /// The visible controls a screen reader would find without a name (their class, objectName and role), after making
    /// accessibility active as a screen reader does; empty when every control has one.
    #[must_use]
    pub fn unnamed_controls(&self) -> Vec<String> {
        self.engine.as_ref().map_or_else(Vec::new, |engine| {
            platform::unnamed_controls(engine)
                .lines()
                .map(str::to_owned)
                .collect()
        })
    }

    /// Writes what the window shows to the PNG `path` (`examples/screenshots.rs`); false without a window or when the file is not
    /// written.
    #[must_use]
    pub fn grab(&self, path: &str) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| platform::grab(engine, &QString::from(path)))
    }

    /// Runs `command` on the session, once it is started, as a bridge does.
    pub fn session(&self, command: impl FnOnce(&kanata_gui_session::Session)) {
        hub::with(command);
    }

    /// Hands every event of the session's from now on to `listener`, on the UI thread, as the bridges get them, until it
    /// returns false.
    pub fn listen(&self, listener: impl Fn(&Event) -> bool + 'static) {
        hub::listen(listener);
    }
}

/// Keeps the single-instance name this launch claimed ([`kanata_gui_session::claim_session`]) until the session starts, which
/// serves it. Call before [`App::new`].
pub fn keep_instance(instance: kanata_gui_session::Instance) {
    hub::keep(instance);
}
