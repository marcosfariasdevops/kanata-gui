//! The tabs of the active preset's layers as a `QAbstractListModel`, a row per layer, for the Keyboard page (#20), and
//! the user's commands on them forwarded to the session. The tabs are core's, in the keyboard view the session sends;
//! this converts them for the QML and decides nothing.

// why: cxx-qt makes a boxed constructor for every object, and this one holds a few ints, flags and strings, which clippy
// finds too small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one is small"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use kanata_gui_session::{Event, LayerId, LayerTab};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 2] = ["name", "active"];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The layers of the active preset, a row each in the preset's order: its `name`, the user's own. Empty without an app preset. `count` is the number of rows; `current` the row of the shown layer
        /// (-1 for none), with its `currentId` and `currentName`. What the shown layer offers: the places a move to the
        /// left or right takes it to (`moveLeftTo`, `moveRightTo`; -1 where it cannot move that way), whether it can be
        /// deleted (`deletable`) and the question a delete asks first (`deleteQuestion`, empty to ask nothing).
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        // The desktop-style tab bar must not be present while the model is temporarily empty during a reset.
        #[qproperty(bool, resetting)]
        #[qproperty(i32, count)]
        #[qproperty(i32, current)]
        #[qproperty(i32, current_id)]
        #[qproperty(QString, current_name)]
        #[qproperty(i32, move_left_to)]
        #[qproperty(i32, move_right_to)]
        #[qproperty(bool, deletable)]
        #[qproperty(QString, delete_question)]
        type LayersModel = super::LayersModelRust;

        /// A change to the layers was refused, and why.
        #[qsignal]
        fn refused(self: Pin<&mut LayersModel>, text: &QString);

        /// Show the layer of the row `row`: the keys show its actions, and a key change changes it.
        #[qinvokable]
        fn show_at(self: Pin<&mut LayersModel>, row: i32);

        /// Add a layer named `name`.
        #[qinvokable]
        fn add(self: Pin<&mut LayersModel>, name: &QString);

        /// Rename the layer `layer`.
        #[qinvokable]
        fn rename(self: Pin<&mut LayersModel>, layer: i32, name: &QString);

        /// Move the layer `layer` to the place `to`.
        #[qinvokable]
        fn move_to(self: Pin<&mut LayersModel>, layer: i32, to: i32);

        /// Delete the layer `layer`, its question answered.
        #[qinvokable]
        fn remove(self: Pin<&mut LayersModel>, layer: i32);

        #[cxx_override]
        fn data(self: &LayersModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &LayersModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &LayersModel) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(self: &LayersModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut LayersModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut LayersModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut LayersModel>);
    }

    impl cxx_qt::Threading for LayersModel {}
    impl cxx_qt::Initialize for LayersModel {}
}

pub struct LayersModelRust {
    resetting: bool,
    count: i32,
    current: i32,
    current_id: i32,
    current_name: QString,
    move_left_to: i32,
    move_right_to: i32,
    deletable: bool,
    delete_question: QString,
    /// The tabs the session sent last.
    tabs: Vec<LayerTab>,
}

impl Default for LayersModelRust {
    fn default() -> Self {
        Self {
            resetting: false,
            count: 0,
            current: -1,
            current_id: -1,
            current_name: QString::default(),
            move_left_to: -1,
            move_right_to: -1,
            deletable: false,
            delete_question: QString::default(),
            tabs: Vec::new(),
        }
    }
}

/// A count or a place as QML's int, -1 for none.
fn int(at: Option<usize>) -> i32 {
    at.and_then(|at| i32::try_from(at).ok()).unwrap_or(-1)
}

/// A layer id from QML's int.
fn layer(id: i32) -> Option<LayerId> {
    u32::try_from(id).ok().map(LayerId)
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::LayersModel {
    fn show_at(self: Pin<&mut Self>, row: i32) {
        let tab = usize::try_from(row)
            .ok()
            .and_then(|row| self.rust().tabs.get(row));
        if let Some(id) = tab.map(|tab| tab.id) {
            hub::with(|session| session.show_layer(id));
        }
    }

    fn add(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        hub::with(|session| session.add_layer(name));
    }

    fn rename(self: Pin<&mut Self>, id: i32, name: &QString) {
        if let Some(id) = layer(id) {
            let name = name.to_string();
            hub::with(|session| session.rename_layer(id, name));
        }
    }

    fn move_to(self: Pin<&mut Self>, id: i32, to: i32) {
        if let (Some(id), Ok(to)) = (layer(id), usize::try_from(to)) {
            hub::with(|session| session.move_layer(id, to));
        }
    }

    fn remove(self: Pin<&mut Self>, id: i32) {
        if let Some(id) = layer(id) {
            hub::with(|session| session.delete_layer(id));
        }
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(tab) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().tabs.get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => QVariant::from(&QString::from(tab.name.as_str())),
            1 => QVariant::from(&tab.active),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().tabs.len()).unwrap_or(i32::MAX)
    }

    // why: a Qt override has to take self, and the roles are the same for every preset
    #[expect(
        clippy::unused_self,
        reason = "a Qt override has to take self, and the roles are the same for every preset"
    )]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    /// Runs on the UI thread: the tabs of the view the session sent. The same layers in the same order are told as
    /// changed rows, so the tab bar keeps its buttons and focus; other tabs are a reset.
    fn show_tabs(mut self: Pin<&mut Self>, tabs: &[LayerTab]) {
        if self.rust().tabs != *tabs {
            let same = self.rust().tabs.len() == tabs.len()
                && self
                    .rust()
                    .tabs
                    .iter()
                    .zip(tabs)
                    .all(|(old, new)| old.id == new.id);
            if same {
                self.as_mut().rust_mut().tabs = tabs.to_vec();
                let last = i32::try_from(tabs.len()).unwrap_or(i32::MAX) - 1;
                if last >= 0 {
                    let root = QModelIndex::default();
                    let (first, last) = (self.index(0, 0, &root), self.index(last, 0, &root));
                    self.as_mut().data_changed(&first, &last, &QList::default());
                }
            } else {
                // Unload the layer tabs before Repeater drops its items during the reset.
                self.as_mut().set_resetting(true);
                // SAFETY: called on this model's own QObject from the Qt thread that runs the queued call; the tabs are
                // replaced only between `begin_reset_model` and `end_reset_model`, so Qt sees one bracketed change.
                unsafe { self.as_mut().begin_reset_model() };
                self.as_mut().rust_mut().tabs = tabs.to_vec();
                // SAFETY: closes the `begin_reset_model` above on the same QObject and thread.
                unsafe { self.as_mut().end_reset_model() };
            }
        }
        let at = tabs.iter().position(|tab| tab.shown);
        let shown = at.and_then(|at| tabs.get(at));
        self.as_mut().set_count(int(Some(tabs.len())));
        self.as_mut()
            .set_current_id(int(shown.and_then(|tab| usize::try_from(tab.id.0).ok())));
        self.as_mut()
            .set_current_name(QString::from(shown.map_or("", |tab| tab.name.as_str())));
        self.as_mut()
            .set_move_left_to(int(shown.and_then(|tab| tab.move_left)));
        self.as_mut()
            .set_move_right_to(int(shown.and_then(|tab| tab.move_right)));
        self.as_mut()
            .set_deletable(shown.is_some_and(|tab| tab.deletable));
        let question = shown
            .and_then(|tab| tab.delete_question.as_ref())
            .map_or_else(String::new, qt);
        self.as_mut()
            .set_delete_question(QString::from(question.as_str()));
        // the place last, so a binding to it sees the rest of the shown layer already
        self.as_mut().set_current(int(at));
        self.set_resetting(false);
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Keyboard(view) => self.show_tabs(&view.layers),
            Event::LayerRefused(message) => self.refused(&QString::from(qt(&message).as_str())),
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::LayersModel {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            if !matches!(event, Event::Keyboard(_) | Event::LayerRefused(_)) {
                return true;
            }
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
