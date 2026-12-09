//! The setup's undo as a `QObject`, for the Setup page (#63): whether a run is under way, what the keyboard access is, and
//! how the last undo ended, in finished words. The steps are the session's; this converts and forwards.

// why: cxx-qt makes a boxed constructor for every object, and this one holds two strings and two flags, which clippy finds too small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one is small"
)]

use core::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use kanata_gui_session::{Event, Session};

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
        /// `busy`: an undo or another run of the setup helper is under way. `access_text`: what the keyboard access is, empty
        /// once this session has it. `result`: how the last undo ended, a line for each step, empty before one;
        /// `result_is_error`: a step of it failed.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, busy)]
        #[qproperty(QString, access_text)]
        #[qproperty(QString, result)]
        #[qproperty(bool, result_is_error)]
        type SetupUndo = super::SetupUndoRust;

        /// Undo the setup, deleting the presets and settings too when `delete_data`.
        #[qinvokable]
        fn undo(self: Pin<&mut SetupUndo>, delete_data: bool);
    }

    impl cxx_qt::Threading for SetupUndo {}
    impl cxx_qt::Initialize for SetupUndo {}
}

#[derive(Default)]
pub struct SetupUndoRust {
    busy: bool,
    access_text: QString,
    result: QString,
    result_is_error: bool,
}

// why: the command forwards to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the command forwards to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::SetupUndo {
    fn undo(self: Pin<&mut Self>, delete_data: bool) {
        hub::with(|session: &Session| session.undo_setup(delete_data));
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Access(access) => {
                let text = access.message().map_or_default(|m| qt(&m));
                self.as_mut().set_access_text(QString::from(text.as_str()));
                self.set_busy(access.busy);
            }
            Event::Undone(undone) => {
                let lines: Vec<String> = undone.messages().iter().map(qt).collect();
                self.as_mut()
                    .set_result(QString::from(lines.join("\n").as_str()));
                self.set_result_is_error(!undone.worked());
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::SetupUndo {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
