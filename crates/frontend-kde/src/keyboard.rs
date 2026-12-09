//! The keyboard view as a `QAbstractListModel`, a row per key, for the Keyboard page (#17). The view is core's, sent by
//! the session; this converts it for the QML and decides nothing.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QSizeF, QString, QVariant,
};
use kanata_gui_session::{Event, KeyView, KeyboardView};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 19] = [
    "keyX",
    "keyY",
    "keyW",
    "keyH",
    "hasExtra",
    "extraX",
    "extraY",
    "extraW",
    "extraH",
    "label",
    "action",
    "remapped",
    "accessibleName",
    "toLeft",
    "toRight",
    "toUp",
    "toDown",
    "code",
    "transparent",
];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qsizef.h");
        type QSizeF = cxx_qt_lib::QSizeF;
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
        /// The keys of the keyboard, a row each, in row-major order. `size` is the keyboard's width and height in key units
        /// (1 is a standard key), which every rectangle fits in. A row has its key's rectangle (`keyX`,
        /// `keyY`, `keyW`, `keyH`) and, for an L-shaped key (`hasExtra`), its second one (`extraX`...), in key units;
        /// its `label`, its `action` (empty unless `remapped`) and its `accessibleName`, in finished words; and the row
        /// the arrow keys move to (`toLeft`, `toRight`, `toUp`, `toDown`; -1 at the edge); its evdev `code`; and whether the
        /// shown layer leaves it `transparent`. `shownLayer` is the name of the
        /// layer whose actions the keys show, empty without an app preset; `note` is what the page says of the view,
        /// empty for nothing.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QSizeF, size)]
        #[qproperty(QString, shown_layer)]
        #[qproperty(QString, note)]
        type KeyboardModel = super::KeyboardModelRust;

        #[cxx_override]
        fn data(self: &KeyboardModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &KeyboardModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &KeyboardModel) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(self: &KeyboardModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut KeyboardModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut KeyboardModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut KeyboardModel>);
    }

    impl cxx_qt::Threading for KeyboardModel {}
    impl cxx_qt::Initialize for KeyboardModel {}
}

#[derive(Default)]
pub struct KeyboardModelRust {
    size: QSizeF,
    shown_layer: QString,
    note: QString,
    /// The view the session sent last; none before the first.
    view: Option<KeyboardView>,
}

impl KeyboardModelRust {
    fn keys(&self) -> &[KeyView] {
        self.view.as_ref().map_or(&[], |view| &view.keys)
    }
}

fn text(message: &kanata_gui_core::text::Message) -> QVariant {
    QVariant::from(&QString::from(qt(message).as_str()))
}

fn row(at: Option<usize>) -> QVariant {
    QVariant::from(&at.and_then(|at| i32::try_from(at).ok()).unwrap_or(-1))
}

impl ffi::KeyboardModel {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(key) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().keys().get(at))
        else {
            return QVariant::default();
        };
        let extra = key.extra.unwrap_or(key.rect);
        let real = |value: f32| QVariant::from(&f64::from(value));
        match role - USER_ROLE {
            0 => real(key.rect.x),
            1 => real(key.rect.y),
            2 => real(key.rect.w),
            3 => real(key.rect.h),
            4 => QVariant::from(&key.extra.is_some()),
            5 => real(extra.x),
            6 => real(extra.y),
            7 => real(extra.w),
            8 => real(extra.h),
            9 => text(&key.label),
            10 => key
                .action
                .as_ref()
                .map_or_else(|| QVariant::from(&QString::default()), text),
            11 => QVariant::from(&key.remapped),
            12 => text(&key.name),
            13 => row(key.neighbours.left),
            14 => row(key.neighbours.right),
            15 => row(key.neighbours.up),
            16 => row(key.neighbours.down),
            17 => QVariant::from(&i32::from(key.code)),
            18 => QVariant::from(&key.transparent),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().keys().len()).unwrap_or(i32::MAX)
    }

    // why: a Qt override has to take self, and the roles are the same for every keyboard
    #[expect(
        clippy::unused_self,
        reason = "a Qt override has to take self, and the roles are the same for every keyboard"
    )]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    /// Runs on the UI thread: the view the session sent. The same keys as before (a new layer, new labels) are told as
    /// changed rows, so the delegates and the key that has focus stay; other keys are a reset.
    fn show(mut self: Pin<&mut Self>, view: KeyboardView) {
        let layer = QString::from(view.layer.as_deref().unwrap_or_default());
        let note = view.note.as_ref().map_or_else(String::new, qt);
        // the size first, so the rows are laid out at the keyboard's new scale
        self.as_mut()
            .set_size(QSizeF::new(f64::from(view.width), f64::from(view.height)));
        self.as_mut().set_shown_layer(layer);
        self.as_mut().set_note(QString::from(note.as_str()));
        let same = self.rust().keys().len() == view.keys.len()
            && self
                .rust()
                .keys()
                .iter()
                .zip(&view.keys)
                .all(|(old, new)| old.code == new.code);
        if same {
            let last = i32::try_from(view.keys.len()).unwrap_or(i32::MAX) - 1;
            self.as_mut().rust_mut().view = Some(view);
            if last >= 0 {
                let root = QModelIndex::default();
                let (first, last) = (self.index(0, 0, &root), self.index(last, 0, &root));
                self.as_mut().data_changed(&first, &last, &QList::default());
            }
            return;
        }
        // SAFETY: called on this model's own QObject from the Qt thread that runs the queued call; the keys are replaced
        // only between `begin_reset_model` and `end_reset_model`, so Qt sees one bracketed change.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().view = Some(view);
        // SAFETY: closes the `begin_reset_model` above on the same QObject and thread.
        unsafe { self.as_mut().end_reset_model() };
    }
}

impl cxx_qt::Initialize for ffi::KeyboardModel {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            let Event::Keyboard(view) = event else {
                return true;
            };
            let view = (**view).clone();
            // a failed queue means the object is gone, and with it the page: the hub drops this listener
            object.queue(move |object| object.show(view)).is_ok()
        });
    }
}
