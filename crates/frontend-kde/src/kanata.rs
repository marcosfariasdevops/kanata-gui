//! kanata's state as a `QObject`: the session's events converted for the QML, and the user's commands forwarded to
//! it (ADR 0008). The object starts the one session as QML creates it; it decides nothing.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use kanata_gui_session::{Event, KanataState, Link, Order, Parts, QuitNote, Session, Unit};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// kanata, as the session reports it. `unit` is `unknown`, `unreachable`, `notInstalled`, `broken`,
        /// `starting`, `running`, `stopping`, `stopped` or `failed`; `failure` and `journal` say why it failed.
        /// `link` is `off`, `connecting`, `connected`, `lost` or `foreign`, with the `version` kanata reported.
        /// `layer` is the active layer, empty while not connected. `busy`: a start or stop runs. `canStart` and
        /// `canStop` say what to offer; `restarts`: Start restarts kanata, so it is called Restart.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, unit)]
        #[qproperty(QString, failure)]
        #[qproperty(QString, journal)]
        #[qproperty(QString, link)]
        #[qproperty(QString, version)]
        #[qproperty(QString, layer)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, can_start)]
        #[qproperty(bool, can_stop)]
        #[qproperty(bool, restarts)]
        type Kanata = super::KanataRust;

        /// A start or a stop ended; `error` is empty when it worked.
        #[qsignal]
        fn finished(self: Pin<&mut Kanata>, error: &QString);

        /// Show the window.
        #[qsignal]
        fn show_window(self: Pin<&mut Kanata>);

        /// Ask before quitting; `note` is `keepsRunning` (kanata keeps running after the app quits) or
        /// `mayKeepRunning` (a start or stop runs, or kanata's state is not known).
        #[qsignal]
        fn confirm_quit(self: Pin<&mut Kanata>, note: &QString);

        /// Quit the app with `code`.
        #[qsignal]
        fn quit(self: Pin<&mut Kanata>, code: i32);

        #[qinvokable]
        fn start(self: Pin<&mut Kanata>);

        #[qinvokable]
        fn stop(self: Pin<&mut Kanata>);

        /// The user closed the window.
        #[qinvokable]
        fn window_closed(self: Pin<&mut Kanata>);

        /// The user confirmed the Quit question.
        #[qinvokable]
        fn quit_confirmed(self: Pin<&mut Kanata>);
    }

    impl cxx_qt::Threading for Kanata {}
    impl cxx_qt::Initialize for Kanata {}
}

// why: each bool backs its own Qt property, which QML binds to by name
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool backs its own Qt property, which QML binds to by name"
)]
#[derive(Default)]
pub struct KanataRust {
    unit: QString,
    failure: QString,
    journal: QString,
    link: QString,
    version: QString,
    layer: QString,
    busy: bool,
    can_start: bool,
    can_stop: bool,
    restarts: bool,
    session: Option<Session>,
}

const fn unit_name(unit: &Unit) -> &'static str {
    match unit {
        Unit::Unknown => "unknown",
        Unit::Unreachable(_) => "unreachable",
        Unit::NotInstalled => "notInstalled",
        Unit::Broken { .. } => "broken",
        Unit::Starting => "starting",
        Unit::Running => "running",
        Unit::Stopping => "stopping",
        Unit::Stopped => "stopped",
        Unit::Failed { .. } => "failed",
    }
}

const fn link_name(link: &Link) -> &'static str {
    match link {
        Link::Off => "off",
        Link::Connecting => "connecting",
        Link::Connected { .. } => "connected",
        Link::Lost => "lost",
        Link::Foreign { .. } => "foreign",
    }
}

impl ffi::Kanata {
    fn command(&self, command: impl FnOnce(&Session)) {
        if let Some(session) = &self.rust().session {
            command(session);
        }
    }

    fn start(self: Pin<&mut Self>) {
        self.command(Session::start_kanata);
    }

    fn stop(self: Pin<&mut Self>) {
        self.command(Session::stop_kanata);
    }

    fn window_closed(self: Pin<&mut Self>) {
        self.command(Session::window_closed);
    }

    fn quit_confirmed(self: Pin<&mut Self>) {
        self.command(Session::quit_confirmed);
    }

    fn show(mut self: Pin<&mut Self>, state: &KanataState) {
        let (failure, journal) = match &state.unit {
            Unit::Failed {
                reason, journal, ..
            } => (reason.clone(), journal.join("\n")),
            Unit::Unreachable(e) => (e.to_string(), String::new()),
            _ => (String::new(), String::new()),
        };
        let version = match &state.link {
            Link::Connected { version }
            | Link::Foreign {
                version: Some(version),
            } => version.as_str(),
            _ => "",
        };
        self.as_mut()
            .set_unit(QString::from(unit_name(&state.unit)));
        self.as_mut().set_failure(QString::from(failure.as_str()));
        self.as_mut().set_journal(QString::from(journal.as_str()));
        self.as_mut()
            .set_link(QString::from(link_name(&state.link)));
        self.as_mut().set_version(QString::from(version));
        self.as_mut()
            .set_layer(QString::from(state.layer.as_deref().unwrap_or_default()));
        let offer = state.offer();
        self.as_mut().set_can_start(offer.start);
        self.as_mut().set_can_stop(offer.stop);
        self.as_mut().set_restarts(offer.restarts);
        self.set_busy(state.busy);
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Kanata(state) => self.show(&state),
            Event::Started(result) => {
                let error = result.err().map_or_default(|e| e.to_string());
                self.finished(&QString::from(error.as_str()));
            }
            Event::Stopped(result) => {
                let error = result.err().map_or_default(|e| e.to_string());
                self.finished(&QString::from(error.as_str()));
            }
            Event::Window(Order::Show) => self.show_window(),
            Event::Window(Order::ConfirmQuit(note)) => {
                self.confirm_quit(&QString::from(match note {
                    QuitNote::KanataKeepsRunning => "keepsRunning",
                    QuitNote::KanataMayKeepRunning => "mayKeepRunning",
                }));
            }
            Event::Window(Order::Quit { code }) => self.as_mut().quit(code),
            // why: the settings page is #32; until then the KDE frontend shows no setting
            Event::Settings(_) | Event::SettingsProblem(_) => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::Kanata {
    fn initialize(mut self: Pin<&mut Self>) {
        let (jobs, events) = (self.qt_thread(), self.qt_thread());
        let session = Session::start(
            Parts::system(),
            move |job| {
                // why: a failed queue means the object is gone, and with it the window
                jobs.queue(move |_| job()).ok();
            },
            move |event| {
                // why: as above
                events.queue(move |object| object.hear(event)).ok();
            },
        );
        self.as_mut().rust_mut().session = Some(session);
    }
}
