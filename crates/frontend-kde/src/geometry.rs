//! The import of a keyboard geometry (#46) as a `QObject`: the file the user chose goes to the session, which reads it into a
//! draft; the dialog then shows one row per key to pick its code from a list, and sends the names back to be saved. What a
//! file may hold, what a refusal says and where the layout is kept are the session's and core's (ADR 0033, ADR 0008).

use core::pin::Pin;
use std::path::PathBuf;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList, QUrl};
use kanata_gui_core::keys;
use kanata_gui_core::text::Message;
use kanata_gui_session::Event;

use crate::hub;
use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The import, in finished words. `ready` once a file was read and its keys wait for their codes: `boardName` is
        /// what the file calls the board, `keyLabels` the keys in the file's order (`#7 "Q"`), `suggested` the kanata name
        /// of the code each legend suggests (empty where it names none) and `codeNames` the kanata names to pick from.
        /// `choices` lists the layouts of a QMK file that holds several, until one is chosen. `refusal` says why the file
        /// or the codes were refused, empty otherwise. `saved` once the board was saved and is in the layout picker.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, ready)]
        #[qproperty(bool, saved)]
        #[qproperty(QString, board_name)]
        #[qproperty(QStringList, key_labels)]
        #[qproperty(QStringList, suggested)]
        #[qproperty(QStringList, code_names)]
        #[qproperty(QStringList, choices)]
        #[qproperty(QString, refusal)]
        type GeometryImport = super::GeometryImportRust;

        /// Read the KLE or QMK file the user chose; `layout` is the one of a QMK file with several, or empty.
        #[qinvokable]
        fn open_file(self: Pin<&mut GeometryImport>, file: &QUrl, layout: &QString);

        /// Choose the layout of the file read last, one of `choices`.
        #[qinvokable]
        fn choose(self: Pin<&mut GeometryImport>, layout: &QString);

        /// Save the board as `name`; `names` has the kanata name picked for each key, one per line, an empty line for a
        /// key left unassigned.
        #[qinvokable]
        fn save(self: Pin<&mut GeometryImport>, name: &QString, names: &QString);

        /// Forget the import, ready for another file.
        #[qinvokable]
        fn reset(self: Pin<&mut GeometryImport>);
    }

    impl cxx_qt::Threading for GeometryImport {}
    impl cxx_qt::Initialize for GeometryImport {}
}

pub struct GeometryImportRust {
    ready: bool,
    saved: bool,
    board_name: QString,
    key_labels: QStringList,
    suggested: QStringList,
    code_names: QStringList,
    choices: QStringList,
    refusal: QString,
    /// The file read last, for the choice of a layout.
    file: Option<PathBuf>,
}

impl Default for GeometryImportRust {
    fn default() -> Self {
        Self {
            ready: false,
            saved: false,
            board_name: QString::default(),
            key_labels: QStringList::default(),
            suggested: QStringList::default(),
            code_names: keys::codes()
                .filter_map(keys::kanata_name)
                .map(QString::from)
                .collect(),
            choices: QStringList::default(),
            refusal: QString::default(),
            file: None,
        }
    }
}

fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

/// The evdev code of the key kanata calls `name`.
fn code_of(name: &str) -> Option<u16> {
    keys::codes().find(|&code| keys::kanata_name(code) == Some(name))
}

impl ffi::GeometryImport {
    fn open_file(mut self: Pin<&mut Self>, file: &QUrl, layout: &QString) {
        let Some(path) = file.to_local_file() else {
            return;
        };
        let path = PathBuf::from(path.to_string());
        self.as_mut().rust_mut().file = Some(path.clone());
        self.as_mut().set_refusal(QString::default());
        self.as_mut().set_saved(false);
        self.as_mut().set_choices(QStringList::default());
        let layout = layout.to_string();
        let layout = (!layout.is_empty()).then_some(layout);
        hub::with(|session| session.import_geometry(path, layout));
    }

    fn choose(mut self: Pin<&mut Self>, layout: &QString) {
        if let Some(path) = self.rust().file.clone() {
            self.as_mut().set_choices(QStringList::default());
            let layout = layout.to_string();
            hub::with(|session| session.import_geometry(path, Some(layout)));
        }
    }

    fn save(mut self: Pin<&mut Self>, name: &QString, names: &QString) {
        self.as_mut().set_refusal(QString::default());
        let codes = names
            .to_string()
            .split('\n')
            .map(code_of)
            .collect::<Vec<_>>();
        let name = name.to_string();
        hub::with(|session| session.save_geometry(name, codes));
    }

    fn reset(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().file = None;
        self.as_mut().set_ready(false);
        self.as_mut().set_saved(false);
        self.as_mut().set_refusal(QString::default());
        self.as_mut().set_choices(QStringList::default());
        self.as_mut().set_key_labels(QStringList::default());
        self.set_suggested(QStringList::default());
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: &Event) {
        match event {
            Event::GeometryDraft(draft) => {
                self.as_mut()
                    .set_board_name(QString::from(draft.name.as_str()));
                self.as_mut().set_key_labels(
                    draft
                        .keys
                        .iter()
                        .map(|k| QString::from(k.label.as_str()))
                        .collect(),
                );
                self.as_mut().set_suggested(
                    draft
                        .keys
                        .iter()
                        .map(|k| {
                            k.suggested
                                .and_then(keys::kanata_name)
                                .map_or_else(QString::default, QString::from)
                        })
                        .collect(),
                );
                self.as_mut().set_refusal(QString::default());
                self.set_ready(true);
            }
            Event::GeometryChoose(names) => {
                self.set_choices(names.iter().map(|n| QString::from(n.as_str())).collect());
            }
            Event::GeometryRefused(message) => self.set_refusal(text(message)),
            Event::GeometrySaved(_) => {
                self.as_mut().set_ready(false);
                self.set_saved(true);
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::GeometryImport {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let event = event.clone();
            // a failed queue means the object is gone, and with it the dialog: the hub drops this listener
            object.queue(move |object| object.hear(&event)).is_ok()
        });
    }
}
