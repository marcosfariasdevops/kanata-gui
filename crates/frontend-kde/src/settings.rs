//! The settings page's `QObject` (#32): the session's settings converted for the QML, and the page's changes forwarded to
//! the session (ADR 0008). Whether a port is taken, and what a change restarts, are the session's; this decides nothing.
//! The physical layout and the kanata check are the `Checks` object's, which the page shows as well.

// why: cxx-qt makes a boxed constructor for every object, and this one holds a few handles, which clippy finds too small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one holds a few handles"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, Session};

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
    }

    impl cxx_qt::Threading for Settings {}
    impl cxx_qt::Initialize for Settings {}
}

pub struct SettingsRust {
    port: i32,
    custom_port: bool,
    port_hint: QString,
    kanata_text: QString,
    custom_kanata: bool,
    follow_layer: bool,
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
            refused: QString::default(),
            problem: QString::default(),
            default_port: 0,
        }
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
