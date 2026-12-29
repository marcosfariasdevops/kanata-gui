//! kanata's state as a `QObject`: the session's events converted for the QML, and the user's commands forwarded to
//! it (ADR 0008). The object starts the one session (`hub`) as QML creates it; it decides nothing.

use core::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, KanataState, Notice, Order, Session, Severity, Unit, WindowState};

use crate::hub;
use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// kanata, as the session reports it, in finished words (`notice`: what the app found wrong with the kanata program, with
        /// its reason on the next line, empty when nothing; `noticeIsError`: it blocks, so it is an error and not a warning): `unitText` and `linkText` say the state of its unit and of
        /// the link, `unitIcon` names the icon of the unit's state; `failure` and `journal` say why the unit failed, under
        /// the heading `journalTitle`. `layer` is the active layer. `busy`: a start or stop runs. `canStart` and `canStop`
        /// say what to offer; `restarts`: Start restarts kanata, so it is called Restart.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, unit_text)]
        #[qproperty(QString, unit_icon)]
        #[qproperty(QString, link_text)]
        #[qproperty(QString, failure)]
        #[qproperty(QString, journal_title)]
        #[qproperty(QString, journal)]
        #[qproperty(QString, layer)]
        #[qproperty(QString, layer_text_title)]
        #[qproperty(QString, layer_text)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, can_start)]
        #[qproperty(bool, can_stop)]
        #[qproperty(bool, restarts)]
        #[qproperty(QString, notice)]
        #[qproperty(bool, notice_is_error)]
        type Kanata = super::KanataRust;

        /// A start or a stop ended; `error` is the words for why it failed, empty when it worked.
        #[qsignal]
        fn finished(self: Pin<&mut Kanata>, error: &QString);

        /// The diagnostic report, finished: put it on the clipboard.
        #[qsignal]
        fn diagnostics_ready(self: Pin<&mut Kanata>, report: &QString);

        /// Show the window.
        #[qsignal]
        fn show_window(self: Pin<&mut Kanata>);

        /// Hide the window: closing it keeps the app in the tray.
        #[qsignal]
        fn hide_window(self: Pin<&mut Kanata>);

        /// Before the window first shows: the size it had (0 for the window's own) and whether it was maximized.
        #[qsignal]
        fn restore_window(self: Pin<&mut Kanata>, width: i32, height: i32, maximized: bool);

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

        /// The user asked to copy the diagnostic report; it comes back as `diagnosticsReady`.
        #[qinvokable]
        fn copy_diagnostics(self: Pin<&mut Kanata>);

        /// The window's size and whether it is maximized, before it closes or Quit is chosen.
        #[qinvokable]
        fn window_state(self: Pin<&mut Kanata>, width: i32, height: i32, maximized: bool);

        /// The user closed the window.
        #[qinvokable]
        fn window_closed(self: Pin<&mut Kanata>);

        /// The user chose Quit.
        #[qinvokable]
        fn quit_chosen(self: Pin<&mut Kanata>);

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
    unit_icon: QString,
    link_text: QString,
    failure: QString,
    journal_title: QString,
    journal: QString,
    layer: QString,
    layer_text_title: QString,
    layer_text: QString,
    busy: bool,
    can_start: bool,
    can_stop: bool,
    restarts: bool,
    notice: QString,
    notice_is_error: bool,
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::Kanata {
    fn start(self: Pin<&mut Self>) {
        hub::with(Session::start_kanata);
    }

    fn stop(self: Pin<&mut Self>) {
        hub::with(Session::stop_kanata);
    }

    fn copy_diagnostics(self: Pin<&mut Self>) {
        hub::with(Session::diagnostics);
    }

    fn window_state(self: Pin<&mut Self>, width: i32, height: i32, maximized: bool) {
        let size = |n: i32| u32::try_from(n).ok().filter(|&n| n > 0);
        let state = WindowState {
            width: size(width),
            height: size(height),
            maximized,
        };
        hub::with(|session| session.window_state(state));
    }

    fn window_closed(self: Pin<&mut Self>) {
        hub::with(Session::window_closed);
    }

    fn quit_chosen(self: Pin<&mut Self>) {
        hub::with(Session::quit_chosen);
    }

    fn quit_confirmed(self: Pin<&mut Self>) {
        hub::with(Session::quit_confirmed);
    }

    fn show(mut self: Pin<&mut Self>, state: &KanataState) {
        let words = state.words();
        let text = |message: &Message| QString::from(qt(message).as_str());
        self.as_mut().set_unit_text(text(&words.unit));
        self.as_mut()
            .set_unit_icon(QString::from(unit_icon(&state.unit)));
        self.as_mut().set_link_text(text(&words.link));
        self.as_mut()
            .set_failure(words.failure.as_ref().map_or_else(QString::default, text));
        self.as_mut().set_journal_title(text(&words.journal_title));
        self.as_mut()
            .set_journal(QString::from(words.journal.join("\n").as_str()));
        self.as_mut().set_layer(text(&words.layer));
        let offer = state.offer();
        self.as_mut().set_can_start(offer.start);
        self.as_mut().set_can_stop(offer.stop);
        self.as_mut().set_restarts(offer.restarts);
        self.set_busy(state.busy);
    }

    /// What the search for the kanata program found: the notice, its reason under it, or nothing.
    fn show_notice(mut self: Pin<&mut Self>, notice: Option<&Notice>) {
        let words = notice.map_or_else(String::new, |n| {
            format!("{}\n{}", qt(&n.message), qt(&n.detail))
        });
        self.as_mut().set_notice(QString::from(words.as_str()));
        self.set_notice_is_error(notice.is_some_and(|n| n.severity == Severity::Error));
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Kanata(state) => self.show(&state),
            Event::Installation(notice) => self.show_notice(notice.as_ref()),
            Event::LayerText(text) => {
                self.as_mut().set_layer_text_title(
                    text.as_ref().map_or_else(QString::default, |t| {
                        QString::from(qt(&t.message()).as_str())
                    }),
                );
                self.set_layer_text(
                    text.as_ref()
                        .map_or_else(QString::default, |t| QString::from(t.text.as_str())),
                );
            }
            Event::Started(result) => {
                let error = result.err().map_or_default(|e| qt(&e.message()));
                self.finished(&QString::from(error.as_str()));
            }
            Event::Stopped(result) => {
                let error = result.err().map_or_default(|e| qt(&e.message()));
                self.finished(&QString::from(error.as_str()));
            }
            Event::Diagnostics(report) => self.diagnostics_ready(&QString::from(report.as_str())),
            Event::Window(Order::Show) => self.show_window(),
            Event::Window(Order::Hide) => self.hide_window(),
            Event::Window(Order::Raise(token)) => {
                if let Some(token) = token {
                    crate::platform::set_activation_token(&token);
                }
                self.show_window();
            }
            Event::Window(Order::Restore(state)) => {
                let size = |n: Option<u32>| n.and_then(|n| i32::try_from(n).ok()).unwrap_or(0);
                self.restore_window(size(state.width), size(state.height), state.maximized);
            }
            Event::Window(Order::ConfirmQuit(note)) => {
                self.confirm_quit(&QString::from(qt(&note.message()).as_str()));
            }
            Event::Window(Order::Quit { code }) => self.as_mut().quit(code),
            // why: the settings are the Settings object's, the keyboards with a preset of their own the ClaimsModel's. The
            // keyboard view is the KeyboardModel's, and the layout reaches the page through it. The checks, with the keyboard
            // access, are the Checks object's, and the Setup page that removes the access is the SetupUndo object's (#63). The
            // changes and their countdown are the Changes object's, a refused change to the layers the LayersModel's.
            Event::Settings(_)
            | Event::Autostart(_)
            | Event::UnitAtLogin(_)
            | Event::Shortcuts(_)
            | Event::SettingsProblem(_)
            | Event::DefaultPort(_)
            | Event::SettingsRefused(_)
            | Event::Layout(_)
            | Event::Keyboard(_)
            | Event::LayerRefused(_)
            | Event::ChordRefused(_)
            | Event::SequenceRefused(_)
            | Event::Recording(_)
            | Event::DefcfgRefused(_)
            | Event::Access(_)
            | Event::Checks(_)
            | Event::SetupEnded { .. }
            | Event::Undone(_)
            | Event::Changes(_)
            | Event::Applied(_)
            | Event::Answered(_)
            | Event::Presets(_)
            | Event::PresetSettings(_)
            | Event::Keyboards(_)
            | Event::KeyboardRefused(_)
            | Event::ConfirmSelect(_)
            | Event::PresetRefused(_)
            | Event::GeometryDraft(_)
            | Event::GeometryChoose(_)
            | Event::GeometryRefused(_)
            | Event::GeometrySaved(_)
            | Event::PresetImported(_)
            | Event::ImportClash(_)
            | Event::PresetExported { .. }
            | Event::PresetConverted { .. }
            | Event::ConvertRefused(_)
            | Event::TextOpened(_)
            | Event::TextChecked(_)
            | Event::TextSaved(_)
            | Event::TextWarned(_)
            | Event::ConfirmDanger(_) => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::Kanata {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let event = event.clone();
            // a failed queue means the object is gone, and with it the window: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
        hub::start(self.qt_thread());
    }
}

/// The icon of the unit's state, from the icon theme: a key of this frontend's (ADR 0011), not words.
fn unit_icon(unit: &Unit) -> &'static str {
    match unit {
        Unit::Running => "media-playback-start",
        Unit::Starting | Unit::Stopping => "emblem-information",
        Unit::Stopped | Unit::NotInstalled => "media-playback-stop",
        Unit::Unknown => "emblem-question",
        Unit::Unreachable(_) | Unit::Broken { .. } | Unit::Failed { .. } => "emblem-error",
    }
}

#[cfg(test)]
mod tests {
    use kanata_gui_core::service::FailReason;

    use super::*;

    #[test]
    fn a_unit_that_cannot_run_shows_the_error_icon() {
        let failed = Unit::Failed {
            reason: FailReason::Exit,
            start_limit_hit: false,
            journal: Vec::new(),
        };
        assert_eq!(unit_icon(&failed), "emblem-error");
        assert_eq!(unit_icon(&Unit::Running), "media-playback-start");
        assert_eq!(unit_icon(&Unit::Stopped), unit_icon(&Unit::NotInstalled));
    }
}
