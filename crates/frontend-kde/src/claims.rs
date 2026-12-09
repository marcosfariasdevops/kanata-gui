//! The keyboards with a preset of their own (#45, [ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)): the
//! settings page's list of the machine's keyboards as a `QAbstractListModel`, a row each, with the claimed ones' preset,
//! and the app presets a claimed keyboard can run. Which keyboard can be claimed and what a claim does are the session's;
//! this converts and forwards (ADR 0008).

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QStringList, QVariant,
};
use kanata_gui_core::store::{Kind, Status};
use kanata_gui_core::text::Message;
use kanata_gui_session::{ClaimRow, Event, InstanceId};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 9] = [
    "name",
    "claimed",
    "connected",
    "claimable",
    "note",
    "preset",
    "port",
    "running",
    "instance",
];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The machine's keyboards and the claimed ones, a row each: its `name`, whether it is `claimed`, `connected` now
        /// and `claimable`, a `note` on what a claim of the name takes (empty for one keyboard), and for a claimed one the
        /// `preset` its kanata runs, its `port` as words, whether it is `running` and its `instance` (0 for none).
        /// `unreadable`: the devices could not be read; `busy`: a claim, a release or a switch runs; `refusal`: why the
        /// last one did not happen, until the next; `presets`: the app presets a claimed keyboard can run.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, unreadable)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, refusal)]
        #[qproperty(QStringList, presets)]
        type ClaimsModel = super::ClaimsModelRust;

        /// Give the keyboard `name` a preset of its own, or take it away.
        #[qinvokable]
        fn claim(self: Pin<&mut ClaimsModel>, name: &QString, on: bool);

        /// Run the preset `name` on the claimed keyboard's kanata of `instance`.
        #[qinvokable]
        fn switch_preset(self: Pin<&mut ClaimsModel>, instance: i32, name: &QString);

        /// Read the machine's keyboards again.
        #[qinvokable]
        fn refresh(self: Pin<&mut ClaimsModel>);

        #[cxx_override]
        fn data(self: &ClaimsModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &ClaimsModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &ClaimsModel) -> QHash_i32_QByteArray;

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut ClaimsModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut ClaimsModel>);
    }

    impl cxx_qt::Threading for ClaimsModel {}
    impl cxx_qt::Initialize for ClaimsModel {}
}

#[derive(Default)]
pub struct ClaimsModelRust {
    unreadable: bool,
    busy: bool,
    refusal: QString,
    presets: QStringList,
    /// The rows the session sent last.
    rows: Vec<ClaimRow>,
}

fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::ClaimsModel {
    fn claim(mut self: Pin<&mut Self>, name: &QString, on: bool) {
        self.as_mut().set_refusal(QString::default());
        let name = name.to_string();
        hub::with(|session| session.claim_keyboard(name, on));
    }

    fn switch_preset(mut self: Pin<&mut Self>, instance: i32, name: &QString) {
        let Some(instance) = u32::try_from(instance)
            .ok()
            .filter(|n| *n > 0)
            .map(InstanceId::Keyboard)
        else {
            return;
        };
        self.as_mut().set_refusal(QString::default());
        let name = name.to_string();
        hub::with(|session| session.switch_keyboard_preset(instance, name));
    }

    fn refresh(self: Pin<&mut Self>) {
        hub::with(kanata_gui_session::Session::refresh_keyboards);
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(row) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().rows.get(at))
        else {
            return QVariant::default();
        };
        let own = row.own.as_ref();
        match role - USER_ROLE {
            0 => QVariant::from(&QString::from(row.name.as_str())),
            1 => QVariant::from(&own.is_some()),
            2 => QVariant::from(&row.connected),
            3 => QVariant::from(&row.claimable),
            4 => QVariant::from(&row.note.as_ref().map_or_else(QString::default, text)),
            5 => QVariant::from(&QString::from(
                own.and_then(|o| o.preset.as_deref()).unwrap_or_default(),
            )),
            6 => QVariant::from(&own.map_or_else(QString::default, |o| {
                text(&Message::InstancePort { port: o.port })
            })),
            7 => QVariant::from(&own.is_some_and(|o| o.running)),
            8 => QVariant::from(&match own.map(|o| o.instance) {
                Some(InstanceId::Keyboard(n)) => i32::try_from(n).unwrap_or(0),
                _ => 0,
            }),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().rows.len()).unwrap_or(i32::MAX)
    }

    // why: a Qt override has to take self, and the roles are the same for every row
    #[expect(
        clippy::unused_self,
        reason = "a Qt override has to take self, and the roles are the same for every row"
    )]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    /// Runs on the UI thread: the rows the session sent, as a reset when they changed.
    fn show_rows(mut self: Pin<&mut Self>, rows: &[ClaimRow]) {
        if self.rust().rows == *rows {
            return;
        }
        // SAFETY: called on this model's own QObject from the Qt thread that runs the queued call; the rows are replaced
        // only between `begin_reset_model` and `end_reset_model`, so Qt sees one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().rows = rows.to_vec();
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread.
        unsafe { self.as_mut().end_reset_model() };
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Keyboards(claims) => {
                self.as_mut().set_unreadable(!claims.readable);
                self.as_mut().set_busy(claims.busy);
                self.show_rows(&claims.rows);
            }
            Event::KeyboardRefused(why) => self.set_refusal(text(&why)),
            Event::Presets(list) => {
                // a claimed keyboard runs an app preset the app can read (ADR 0029)
                self.set_presets(
                    list.items
                        .iter()
                        .filter(|item| {
                            matches!(item.kind, Kind::App)
                                && matches!(item.status, Status::Readable)
                        })
                        .map(|item| QString::from(item.name.as_str()))
                        .collect(),
                );
            }
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::ClaimsModel {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            if !matches!(
                event,
                Event::Keyboards(_) | Event::KeyboardRefused(_) | Event::Presets(_)
            ) {
                return true;
            }
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
