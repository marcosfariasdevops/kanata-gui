//! The active preset's chords (#43) as a `QAbstractListModel`, a row per chord, for the list beside the keyboard on the
//! Keyboard page, and the user's changes to them forwarded to the session. The rows are core's, in the keyboard view the
//! session sends; this converts them for the QML and decides nothing. A chord's keys and action are picked and set
//! through the KeyEditor.

// why: cxx-qt makes a boxed constructor for every object, and this one holds a few lists and strings, which clippy finds
// too small to box
#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt makes a boxed constructor for every object, and this one is small"
)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QStringList, QVariant,
};
use kanata_gui_core::text::Message;
use kanata_gui_session::{ChordChange, ChordRelease, ChordView, Event, LayerId};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 6] = ["keys", "action", "warning", "timeout", "release", "layers"];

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
        /// The chords of the active preset, a row each in the list's order: its `keys` and its `action` in words, the
        /// `warning` about a key that is also a tap-hold (empty for none), its `timeout` in ms, the row of its `release` in
        /// `releaseNames`, and `layers`, a bit per row of `layerNames` it is on. `count` is the number of rows, and
        /// `shown` whether there is an app preset whose chords can be listed. The words of the list are its own
        /// properties: the section's `heading`, `intro` and `empty`, the buttons (`addText`, `editText`, `removeText`),
        /// the fields' labels (`labelTimeout`, `labelRelease`, `labelLayers`) and what to do while picking the keys of
        /// a new chord (`pickIntro`, `pickNext`, `cancelPick`).
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(i32, count)]
        #[qproperty(bool, shown)]
        #[qproperty(QStringList, layer_names)]
        #[qproperty(QStringList, release_names)]
        #[qproperty(QString, heading)]
        #[qproperty(QString, intro)]
        #[qproperty(QString, empty)]
        #[qproperty(QString, add_text)]
        #[qproperty(QString, edit_text)]
        #[qproperty(QString, remove_text)]
        #[qproperty(QString, label_timeout)]
        #[qproperty(QString, label_release)]
        #[qproperty(QString, label_layers)]
        #[qproperty(QString, pick_intro)]
        #[qproperty(QString, pick_next)]
        #[qproperty(QString, cancel_pick)]
        type ChordsModel = super::ChordsModelRust;

        /// A change to the chords was refused, and why.
        #[qsignal]
        fn refused(self: Pin<&mut ChordsModel>, text: &QString);

        /// Give the chord of the row `row` the timeout `ms`.
        #[qinvokable]
        fn set_timeout(self: Pin<&mut ChordsModel>, row: i32, ms: i32);

        /// Release the chord of the row `row` as the row `release` of `releaseNames` says.
        #[qinvokable]
        fn set_release(self: Pin<&mut ChordsModel>, row: i32, release: i32);

        /// Turn the chord of the row `row` on, or off, on the layer of the row `layer` of `layerNames`.
        #[qinvokable]
        fn set_layer_on(self: Pin<&mut ChordsModel>, row: i32, layer: i32, on: bool);

        /// Remove the chord of the row `row`.
        #[qinvokable]
        fn remove(self: Pin<&mut ChordsModel>, row: i32);

        #[cxx_override]
        fn data(self: &ChordsModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &ChordsModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &ChordsModel) -> QHash_i32_QByteArray;

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut ChordsModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut ChordsModel>);
    }

    impl cxx_qt::Threading for ChordsModel {}
    impl cxx_qt::Initialize for ChordsModel {}
}

pub struct ChordsModelRust {
    count: i32,
    shown: bool,
    layer_names: QStringList,
    release_names: QStringList,
    heading: QString,
    intro: QString,
    empty: QString,
    add_text: QString,
    edit_text: QString,
    remove_text: QString,
    label_timeout: QString,
    label_release: QString,
    label_layers: QString,
    pick_intro: QString,
    pick_next: QString,
    cancel_pick: QString,
    /// The chords the session sent last.
    chords: Vec<ChordView>,
    /// The layers of the view the session sent last, by id and name, which the bits of `layers` follow.
    layers: Vec<(LayerId, String)>,
}

/// The message as the QML shows it.
fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

/// What a release behaviour is called in the list.
const fn release_message(release: ChordRelease) -> Message {
    match release {
        ChordRelease::FirstRelease => Message::ChordReleaseFirst,
        ChordRelease::AllReleased => Message::ChordReleaseAll,
    }
}

impl Default for ChordsModelRust {
    fn default() -> Self {
        Self {
            count: 0,
            shown: false,
            layer_names: QStringList::default(),
            release_names: ChordRelease::ALL
                .iter()
                .map(|release| text(&release_message(*release)))
                .collect(),
            heading: text(&Message::Chords),
            intro: text(&Message::ChordsIntro),
            empty: text(&Message::ChordsEmpty),
            add_text: text(&Message::AddChord),
            edit_text: text(&Message::EditChord),
            remove_text: text(&Message::RemoveChord),
            label_timeout: text(&Message::LabelChordTimeout),
            label_release: text(&Message::LabelChordRelease),
            label_layers: text(&Message::LabelChordLayers),
            pick_intro: text(&Message::ChordPickIntro),
            pick_next: text(&Message::ChordPickNext),
            cancel_pick: text(&Message::CancelPick),
            chords: Vec::new(),
            layers: Vec::new(),
        }
    }
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::ChordsModel {
    fn set_timeout(self: Pin<&mut Self>, row: i32, ms: i32) {
        if let (Ok(at), Ok(ms)) = (usize::try_from(row), u16::try_from(ms)) {
            hub::with(|session| session.change_chord(ChordChange::Timeout { at, ms }));
        }
    }

    fn set_release(self: Pin<&mut Self>, row: i32, release: i32) {
        let release = usize::try_from(release)
            .ok()
            .and_then(|at| ChordRelease::ALL.get(at).copied());
        if let (Ok(at), Some(release)) = (usize::try_from(row), release) {
            hub::with(|session| session.change_chord(ChordChange::Release { at, release }));
        }
    }

    fn set_layer_on(self: Pin<&mut Self>, row: i32, layer: i32, on: bool) {
        let layer = usize::try_from(layer)
            .ok()
            .and_then(|at| self.rust().layers.get(at))
            .map(|(id, _)| *id);
        if let (Ok(at), Some(layer)) = (usize::try_from(row), layer) {
            hub::with(|session| session.change_chord(ChordChange::Layer { at, layer, on }));
        }
    }

    fn remove(self: Pin<&mut Self>, row: i32) {
        if let Ok(at) = usize::try_from(row) {
            hub::with(|session| session.change_chord(ChordChange::Remove { at }));
        }
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(chord) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().chords.get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => QVariant::from(&text(&chord.keys)),
            1 => QVariant::from(&text(&chord.action)),
            2 => QVariant::from(&chord.warning.as_ref().map_or_else(QString::default, text)),
            3 => QVariant::from(&i32::from(chord.chord.timeout)),
            4 => {
                let at = ChordRelease::ALL
                    .iter()
                    .position(|release| *release == chord.chord.release);
                QVariant::from(&at.and_then(|at| i32::try_from(at).ok()).unwrap_or(0))
            }
            5 => {
                let bits = chord
                    .layers
                    .iter()
                    .enumerate()
                    .filter(|(at, on)| **on && *at < 31)
                    .fold(0_i32, |bits, (at, _)| bits | (1 << at));
                QVariant::from(&bits)
            }
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().chords.len()).unwrap_or(i32::MAX)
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

    /// Runs on the UI thread: the chords and layers of the view the session sent.
    fn show(
        mut self: Pin<&mut Self>,
        chords: Vec<ChordView>,
        layers: Vec<(LayerId, String)>,
        shown: bool,
    ) {
        if self.rust().chords != chords || self.rust().layers != layers {
            // SAFETY: called on this model's own QObject from the Qt thread that runs the queued call; the rows are
            // replaced only between `begin_reset_model` and `end_reset_model`, so Qt sees one bracketed change.
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().chords = chords;
            self.as_mut().rust_mut().layers = layers;
            // SAFETY: closes the `begin_reset_model` above on the same QObject and thread.
            unsafe { self.as_mut().end_reset_model() };
        }
        let names: QStringList = self
            .rust()
            .layers
            .iter()
            .map(|(_, name)| QString::from(name.as_str()))
            .collect();
        let count = i32::try_from(self.rust().chords.len()).unwrap_or(i32::MAX);
        self.as_mut().set_layer_names(names);
        self.as_mut().set_shown(shown);
        self.set_count(count);
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Keyboard(view) => {
                let view = *view;
                let shown = view.chord_editor.is_some();
                let layers = view
                    .layers
                    .into_iter()
                    .map(|tab| (tab.id, tab.name))
                    .collect();
                self.show(view.chords, layers, shown);
            }
            Event::ChordRefused(message) => self.refused(&text(&message)),
            _ => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::ChordsModel {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            if !matches!(event, Event::Keyboard(_) | Event::ChordRefused(_)) {
                return true;
            }
            let event = event.clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
