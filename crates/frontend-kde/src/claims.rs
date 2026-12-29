//! The keyboards with a preset of their own (#45, [ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)): the
//! settings page's list of the machine's keyboards as a `QAbstractListModel`, a row each, with the claimed ones' preset,
//! and the app presets a claimed keyboard can run. Which keyboard can be claimed and what a claim does are the session's;
//! this converts and forwards (ADR 0008).

// why: cxx-qt makes a boxed constructor for every object, and this one holds a few lists and flags, which clippy finds too
// small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one is small"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QStringList, QVariant,
};
use kanata_gui_core::store::{Kind, Status};
use kanata_gui_core::text::Message;
use kanata_gui_session::{ClaimRow, Event, InstanceId, KeyboardClaims};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 11] = [
    "name",
    "claimed",
    "connected",
    "claimable",
    "note",
    "preset",
    "port",
    "running",
    "instance",
    "runState",
    "problem",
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
        /// `preset` its kanata runs, its `port` as words, whether it is `running`, its `runState` as words (running, failed or
        /// stopped), why its last start failed (`problem`, empty for none) and its `instance` (0 for none).
        /// `unreadable`: the devices could not be read; `busy`: a claim, a release or a switch runs; `refusal`: why the
        /// last one did not happen, until the next; `presets`: the app presets a claimed keyboard can run;
        /// `instance_names`: the instances the window can show, the default one first, empty while no keyboard is
        /// claimed; `shown_index`: the one it shows, in that list.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, unreadable)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, refusal)]
        #[qproperty(QStringList, presets)]
        #[qproperty(QStringList, instance_names)]
        #[qproperty(i32, shown_index)]
        type ClaimsModel = super::ClaimsModelRust;

        /// Show the instance at `index` of `instance_names` in the window.
        #[qinvokable]
        fn show(self: Pin<&mut ClaimsModel>, index: i32);

        /// Start the claimed keyboard's kanata of `instance` again, after it failed.
        #[qinvokable]
        fn start_again(self: Pin<&mut ClaimsModel>, instance: i32);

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
    instance_names: QStringList,
    shown_index: i32,
    /// The rows the session sent last.
    rows: Vec<ClaimRow>,
    /// The instances of `instance_names`, in its order.
    instances: Vec<InstanceId>,
}

/// The claimed keyboard's instance a QML number names: 1 and up.
fn keyboard(instance: i32) -> Option<InstanceId> {
    u32::try_from(instance)
        .ok()
        .filter(|n| *n > 0)
        .map(InstanceId::Keyboard)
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
        let Some(instance) = keyboard(instance) else {
            return;
        };
        self.as_mut().set_refusal(QString::default());
        let name = name.to_string();
        hub::with(|session| session.switch_keyboard_preset(instance, name));
    }

    fn show(mut self: Pin<&mut Self>, index: i32) {
        let Some(instance) = usize::try_from(index)
            .ok()
            .and_then(|at| self.rust().instances.get(at).copied())
        else {
            return;
        };
        self.as_mut().set_refusal(QString::default());
        hub::with(|session| session.show_instance(instance));
    }

    fn start_again(mut self: Pin<&mut Self>, instance: i32) {
        let Some(instance) = keyboard(instance) else {
            return;
        };
        self.as_mut().set_refusal(QString::default());
        hub::with(|session| session.start_keyboard(instance));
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
            9 => QVariant::from(&own.map_or_else(QString::default, |o| {
                text(&if o.running {
                    Message::UnitRunning
                } else if o.failed {
                    Message::UnitFailed
                } else {
                    Message::UnitStopped
                })
            })),
            10 => QVariant::from(
                &own.and_then(|o| o.problem.as_ref())
                    .map_or_else(QString::default, text),
            ),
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

    /// Runs on the UI thread: the instances the window can show, and the one it shows.
    fn show_instances(mut self: Pin<&mut Self>, claims: &KeyboardClaims) {
        let claimed: Vec<(InstanceId, &str)> = claims
            .rows
            .iter()
            .filter_map(|row| {
                row.own
                    .as_ref()
                    .map(|own| (own.instance, row.name.as_str()))
            })
            .collect();
        let mut instances = Vec::new();
        let mut names = Vec::new();
        if !claimed.is_empty() {
            instances.push(InstanceId::Default);
            names.push(text(&Message::InstanceDefault));
            for (instance, name) in claimed {
                instances.push(instance);
                names.push(QString::from(name));
            }
        }
        let shown = instances
            .iter()
            .position(|i| *i == claims.shown)
            .and_then(|at| i32::try_from(at).ok())
            .unwrap_or(0);
        self.as_mut().rust_mut().instances = instances;
        self.as_mut()
            .set_instance_names(names.into_iter().collect());
        self.as_mut().set_shown_index(shown);
    }

    /// Runs on the UI thread: the rows the session sent, as a reset when they changed or when `again` (a refusal puts back
    /// what a control changed that the session did not follow).
    fn show_rows(mut self: Pin<&mut Self>, rows: &[ClaimRow], again: bool) {
        if !again && self.rust().rows == *rows {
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
                self.as_mut().show_instances(&claims);
                self.show_rows(&claims.rows, false);
            }
            Event::KeyboardRefused(why) => {
                self.as_mut().set_refusal(text(&why));
                let rows = self.rust().rows.clone();
                self.show_rows(&rows, true);
            }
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
