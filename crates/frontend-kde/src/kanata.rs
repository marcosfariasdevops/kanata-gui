//! kanata's state as a `QObject`: the session's events converted for the QML, and the user's commands forwarded to
//! it (ADR 0008). The object starts the one session as QML creates it; it decides nothing.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, KanataState, Order, Parts, Session, Unit};

use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// kanata, as the session reports it, in finished words: `unitText` and `linkText` say the state of its unit and of
        /// the link; `failure` and `journal` say why the unit failed, under the heading `journalTitle`. `layer` is the
        /// active layer. `busy`: a start or stop runs. `canStart` and `canStop` say what to offer; `restarts`: Start
        /// restarts kanata, so it is called Restart.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, unit_text)]
        #[qproperty(QString, link_text)]
        #[qproperty(QString, failure)]
        #[qproperty(QString, journal_title)]
        #[qproperty(QString, journal)]
        #[qproperty(QString, layer)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, can_start)]
        #[qproperty(bool, can_stop)]
        #[qproperty(bool, restarts)]
        type Kanata = super::KanataRust;

        /// A start or a stop ended; `error` is the words for why it failed, empty when it worked.
        #[qsignal]
        fn finished(self: Pin<&mut Kanata>, error: &QString);

        /// Show the window.
        #[qsignal]
        fn show_window(self: Pin<&mut Kanata>);

        /// Ask before quitting; `note` says what happens to kanata.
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
    unit_text: QString,
    link_text: QString,
    failure: QString,
    journal_title: QString,
    journal: QString,
    layer: QString,
    busy: bool,
    can_start: bool,
    can_stop: bool,
    restarts: bool,
    session: Option<Session>,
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
        let (failure, lines) = match &state.unit {
            Unit::Failed {
                reason, journal, ..
            } => (qt(&reason.message()), journal.clone()),
            Unit::Unreachable(e) => (e.to_string(), Vec::new()),
            _ => (String::new(), Vec::new()),
        };
        let count = u32::try_from(lines.len()).unwrap_or(u32::MAX);
        let layer = state.layer.clone().unwrap_or_else(|| qt(&Message::NoLayer));
        self.as_mut()
            .set_unit_text(QString::from(qt(&state.unit.message()).as_str()));
        self.as_mut()
            .set_link_text(QString::from(qt(&state.link.message()).as_str()));
        self.as_mut().set_failure(QString::from(failure.as_str()));
        self.as_mut()
            .set_journal_title(QString::from(qt(&Message::JournalTitle { count }).as_str()));
        self.as_mut()
            .set_journal(QString::from(lines.join("\n").as_str()));
        self.as_mut().set_layer(QString::from(layer.as_str()));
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
                let error = result.err().map_or_default(|e| qt(&e.message()));
                self.finished(&QString::from(error.as_str()));
            }
            Event::Stopped(result) => {
                let error = result.err().map_or_default(|e| qt(&e.message()));
                self.finished(&QString::from(error.as_str()));
            }
            Event::Window(Order::Show) => self.show_window(),
            Event::Window(Order::ConfirmQuit(note)) => {
                self.confirm_quit(&QString::from(qt(&note.message()).as_str()));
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
