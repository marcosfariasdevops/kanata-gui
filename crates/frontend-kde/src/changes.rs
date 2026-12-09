//! The active preset's changes and the countdown of an applied one as a `QObject`, for the Keyboard page (#65): the
//! session's events converted for the QML, and the user's commands forwarded to it (ADR 0008). It decides nothing.

// why: cxx-qt makes a boxed constructor for every object, and this one holds one string and four flags, which clippy finds
// too small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one is small"
)]

use core::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use kanata_gui_session::{Action, Event, Session};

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
        /// The changes, in finished words: `message` says what waits (the question with the seconds left while a change runs
        /// on trial, the unapplied changes otherwise; empty for nothing). `editable`: the active preset's keys can be
        /// changed now. `canApply` offers Apply and Discard, `canKeep` Keep and Revert; `onTrial`: a change waits for
        /// Keep or Revert.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, message)]
        #[qproperty(bool, editable)]
        #[qproperty(bool, can_apply)]
        #[qproperty(bool, can_keep)]
        #[qproperty(bool, on_trial)]
        type Changes = super::ChangesRust;

        /// An apply, Keep or Revert ended with something to say: why an apply failed, or how the question was answered.
        #[qsignal]
        fn told(self: Pin<&mut Changes>, text: &QString);

        #[qinvokable]
        fn apply(self: Pin<&mut Changes>);

        #[qinvokable]
        fn discard(self: Pin<&mut Changes>);

        #[qinvokable]
        fn keep(self: Pin<&mut Changes>);

        #[qinvokable]
        fn revert(self: Pin<&mut Changes>);

        /// The key with evdev `code` does nothing.
        #[qinvokable]
        fn disable_key(self: Pin<&mut Changes>, code: i32);

        /// The key with evdev `code` does what its cap says again.
        #[qinvokable]
        fn reset_key(self: Pin<&mut Changes>, code: i32);
    }

    impl cxx_qt::Threading for Changes {}
    impl cxx_qt::Initialize for Changes {}
}

// why: each bool backs its own Qt property, which QML binds to by name
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool backs its own Qt property, which QML binds to by name"
)]
#[derive(Default)]
pub struct ChangesRust {
    message: QString,
    editable: bool,
    can_apply: bool,
    can_keep: bool,
    on_trial: bool,
}

fn set_key(code: i32, action: Action) {
    if let Ok(code) = u16::try_from(code) {
        hub::with(|session| session.set_key(code, action));
    }
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::Changes {
    fn apply(self: Pin<&mut Self>) {
        hub::with(Session::apply_changes);
    }

    fn discard(self: Pin<&mut Self>) {
        hub::with(Session::discard_changes);
    }

    fn keep(self: Pin<&mut Self>) {
        hub::with(Session::keep_changes);
    }

    fn revert(self: Pin<&mut Self>) {
        hub::with(Session::revert_changes);
    }

    fn disable_key(self: Pin<&mut Self>, code: i32) {
        set_key(code, Action::NoOp);
    }

    fn reset_key(self: Pin<&mut Self>, code: i32) {
        set_key(code, Action::Passthrough);
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Changes(changes) => {
                let message = changes.message().map_or_else(String::new, |m| qt(&m));
                self.as_mut().set_message(QString::from(message.as_str()));
                self.as_mut()
                    .set_editable(changes.editable && changes.revert_in.is_none() && !changes.busy);
                self.as_mut().set_can_apply(changes.offers_apply());
                self.as_mut().set_can_keep(changes.offers_keep());
                self.set_on_trial(changes.revert_in.is_some());
            }
            Event::Applied(Err(e)) => self.told(&QString::from(qt(&e.message()).as_str())),
            Event::Answered(answered) => {
                if let Some(message) = answered.message() {
                    self.told(&QString::from(qt(&message).as_str()));
                }
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::Changes {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            if !matches!(
                event,
                Event::Changes(_) | Event::Applied(_) | Event::Answered(_)
            ) {
                return true;
            }
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
