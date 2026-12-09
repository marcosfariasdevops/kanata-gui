//! The settings page's `QObject` (#32): the session's settings converted for the QML, and the page's changes forwarded to
//! the session (ADR 0008). Whether a port is taken, and what a change restarts, are the session's; this decides nothing.
//! The physical layout and the kanata check are the `Checks` object's, which the page shows as well.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};
use kanata_gui_core::text::Message;
use kanata_gui_session::{AutostartState, Event, Session, ShortcutAction, ShortcutsState};

use crate::hub;
use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The settings, as the session reports them, in finished words. `port` is the port kanata listens on and
        /// `customPort` whether the settings name it; `portHint` says what it is and the default. `kanataText` names the
        /// kanata program the settings choose, or the bundled one; `customKanata` whether they choose one. `refused` says
        /// why the last change was refused, `problem` what is wrong with a settings file; each is empty when there is
        /// nothing to say.
        #[qobject]
        #[qml_element]
        #[qproperty(i32, port)]
        #[qproperty(bool, custom_port)]
        #[qproperty(QString, port_hint)]
        #[qproperty(QString, kanata_text)]
        #[qproperty(bool, custom_kanata)]
        #[qproperty(bool, follow_layer)]
        #[qproperty(bool, autostart)]
        #[qproperty(bool, autostart_busy)]
        #[qproperty(bool, autostart_available)]
        #[qproperty(QString, autostart_note)]
        #[qproperty(QString, shortcuts_label)]
        #[qproperty(QString, shortcuts)]
        #[qproperty(bool, kanata_at_login)]
        #[qproperty(QString, kanata_login_note)]
        #[qproperty(QString, refused)]
        #[qproperty(QString, problem)]
        type Settings = super::SettingsRust;

        /// The settings were told again, changed or not: a field the user edited shows them again.
        #[qsignal]
        fn shown(self: Pin<&mut Settings>);

        /// Set the port kanata listens on; a value that is not a port is ignored.
        #[qinvokable]
        fn change_port(self: Pin<&mut Settings>, port: i32);

        /// Go back to the default port.
        #[qinvokable]
        fn use_default_port(self: Pin<&mut Settings>);

        /// Run the kanata program the file chooser picked; a URL that is not a local file is ignored.
        #[qinvokable]
        fn choose_kanata(self: Pin<&mut Settings>, url: &QUrl);

        /// Set whether the keyboard view follows kanata's active layer.
        #[qinvokable]
        fn change_follow_layer(self: Pin<&mut Settings>, on: bool);

        /// Run the bundled kanata.
        #[qinvokable]
        fn use_bundled_kanata(self: Pin<&mut Settings>);

        /// Start the app when the user logs in, or stop doing it.
        #[qinvokable]
        fn change_autostart(self: Pin<&mut Settings>, on: bool);

        /// Start kanata's unit when the user logs in, or stop doing it.
        #[qinvokable]
        fn change_kanata_at_login(self: Pin<&mut Settings>, on: bool);
    }

    impl cxx_qt::Threading for Settings {}
    impl cxx_qt::Initialize for Settings {}
}

// why: each bool backs its own Qt property, which QML binds to by name
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool backs its own Qt property, which QML binds to by name"
)]
pub struct SettingsRust {
    port: i32,
    custom_port: bool,
    port_hint: QString,
    kanata_text: QString,
    custom_kanata: bool,
    follow_layer: bool,
    /// Whether the app starts at login, as the desktop last said, and whether the desktop's answer is awaited
    /// (the setting shows busy) or it cannot be changed at all (the setting is disabled); the note is the reason.
    autostart: bool,
    autostart_busy: bool,
    autostart_available: bool,
    autostart_note: QString,
    /// The heading of the global shortcuts, and what the desktop has of them: each action with its shortcut, one per
    /// line, or why there are none.
    shortcuts_label: QString,
    shortcuts: QString,
    /// Whether kanata's unit starts at login, and why the last change did not happen.
    kanata_at_login: bool,
    kanata_login_note: QString,
    refused: QString,
    problem: QString,
    /// The port used while the settings name none.
    default_port: u16,
}

impl Default for SettingsRust {
    fn default() -> Self {
        Self {
            port: 0,
            custom_port: false,
            port_hint: QString::default(),
            kanata_text: text(&Message::BundledKanataChosen),
            custom_kanata: false,
            follow_layer: false,
            autostart: false,
            autostart_busy: false,
            autostart_available: true,
            autostart_note: QString::default(),
            shortcuts_label: text(&Message::ShortcutsLabel),
            shortcuts: QString::default(),
            kanata_at_login: false,
            kanata_login_note: QString::default(),
            refused: QString::default(),
            problem: QString::default(),
            default_port: 0,
        }
    }
}

/// One line of the shortcuts: the action and what the user assigned to it, or that nothing is.
fn shortcut_line(action: ShortcutAction, trigger: &str) -> String {
    let action = qt(&action.description());
    if trigger.is_empty() {
        qt(&Message::ShortcutUnassigned { action })
    } else {
        qt(&Message::ShortcutAssigned {
            action,
            trigger: trigger.to_owned(),
        })
    }
}

fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

impl ffi::Settings {
    fn change_port(mut self: Pin<&mut Self>, port: i32) {
        let Ok(port) = u16::try_from(port) else {
            return;
        };
        if port == 0 {
            return;
        }
        self.as_mut().set_refused(QString::default());
        hub::with(|session| session.set_port(Some(port)));
    }

    fn use_default_port(mut self: Pin<&mut Self>) {
        self.as_mut().set_refused(QString::default());
        hub::with(|session| session.set_port(None));
    }

    fn choose_kanata(mut self: Pin<&mut Self>, url: &QUrl) {
        let Some(path) = url.to_local_file() else {
            return;
        };
        self.as_mut().set_refused(QString::default());
        let path = std::path::PathBuf::from(path.to_string());
        hub::with(|session| session.choose_kanata(path));
    }

    fn change_follow_layer(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().set_refused(QString::default());
        hub::with(|session| session.set_follow_layer(on));
    }

    fn use_bundled_kanata(mut self: Pin<&mut Self>) {
        self.as_mut().set_refused(QString::default());
        hub::with(Session::use_bundled_kanata);
    }

    fn change_autostart(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().set_refused(QString::default());
        hub::with(|session| session.set_autostart(on));
    }

    fn change_kanata_at_login(mut self: Pin<&mut Self>, on: bool) {
        self.as_mut().set_refused(QString::default());
        hub::with(|session| session.set_kanata_at_login(on));
    }

    /// Shows what the desktop says of the start at login.
    fn hear_autostart(mut self: Pin<&mut Self>, state: &AutostartState) {
        let (on, busy, available, note) = match state {
            AutostartState::Enabled => (true, false, true, None),
            AutostartState::Disabled => (false, false, true, None),
            AutostartState::Pending => (
                self.rust().autostart,
                true,
                true,
                Some(Message::AutostartPending),
            ),
            AutostartState::Failed { was, why } => (*was, false, true, Some(why.clone())),
            AutostartState::Unavailable(why) => (false, false, false, Some(why.clone())),
        };
        self.as_mut().set_autostart(on);
        self.as_mut().set_autostart_busy(busy);
        self.as_mut().set_autostart_available(available);
        self.as_mut()
            .set_autostart_note(note.map_or_else(QString::default, |note| text(&note)));
        self.shown();
    }

    /// Shows what the desktop says of the global shortcuts.
    fn hear_shortcuts(mut self: Pin<&mut Self>, state: &ShortcutsState) {
        let shown = match state {
            ShortcutsState::Pending => qt(&Message::ShortcutsPending),
            ShortcutsState::Bound(actions) => actions
                .iter()
                .map(|(action, trigger)| shortcut_line(*action, trigger))
                .collect::<Vec<_>>()
                .join("\n"),
            ShortcutsState::Failed(why) | ShortcutsState::Unavailable(why) => qt(why),
        };
        self.as_mut().set_shortcuts(QString::from(shown.as_str()));
        self.shown();
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: &Event) {
        match event {
            Event::DefaultPort(port) => {
                self.as_mut().rust_mut().default_port = *port;
                self.as_mut()
                    .set_port_hint(text(&Message::PortHint { port: *port }));
            }
            Event::Settings(settings) => {
                let port = settings.port.unwrap_or(self.rust().default_port);
                self.as_mut().set_port(i32::from(port));
                self.as_mut().set_custom_port(settings.port.is_some());
                self.as_mut()
                    .set_kanata_text(settings.kanata.as_deref().map_or_else(
                        || text(&Message::BundledKanataChosen),
                        |path| QString::from(path.display().to_string().as_str()),
                    ));
                self.as_mut().set_custom_kanata(settings.kanata.is_some());
                self.as_mut().set_follow_layer(settings.follow_layer);
                self.shown();
            }
            Event::Autostart(state) => self.hear_autostart(state),
            Event::Shortcuts(state) => self.hear_shortcuts(state),
            Event::UnitAtLogin(unit) => {
                self.as_mut().set_kanata_at_login(unit.enabled);
                self.as_mut()
                    .set_kanata_login_note(unit.note.as_ref().map_or_else(QString::default, text));
                self.shown();
            }
            Event::SettingsRefused(refused) => {
                self.set_refused(text(&refused.message()));
            }
            Event::SettingsProblem(problem) => {
                self.set_problem(text(&problem.message()));
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::Settings {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let event = event.clone();
            // a failed queue means the object is gone, and with it the window: the hub drops this listener
            object.queue(move |object| object.hear(&event)).is_ok()
        });
    }
}
