//! The preset settings page's `QObject` (#31): the settings of the shown preset, and the machine's keyboards as a
//! `QAbstractListModel`, a row each, converted for the QML; the user's changes are forwarded to the session (ADR 0008).
//! What a setting does, which keyboards can be left alone and what a change restarts are core's and the session's; this
//! decides nothing. The page's words are constant properties, so the page holds no sentence (ADR 0011).

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, KeyboardRow, MouseTimings, TapHoldTimings};

use crate::hub;
use crate::text::qt;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegate reads, in role order.
const ROLES: [&str; 5] = ["name", "excluded", "connected", "excludable", "note"];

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
        /// The keyboards of the machine and the ones to leave alone, a row each: its `name`, whether it is `excluded`,
        /// `connected` now and `excludable`, and a `note` that says what is odd about it (empty for nothing). `available`:
        /// there is an app preset to show; `processUnmappedKeys` and `unmappedForced` (a tap-hold needs it on) are its
        /// setting, `tapTimeout` and `holdTimeout` the timings of its tap-holds, and `unreadable` says the list of
        /// keyboards could not be read. The rest are the page's words.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, available)]
        #[qproperty(bool, process_unmapped_keys)]
        #[qproperty(bool, unmapped_forced)]
        #[qproperty(i32, tap_timeout)]
        #[qproperty(i32, hold_timeout)]
        #[qproperty(i32, one_shot_timeout)]
        #[qproperty(i32, wheel_interval)]
        #[qproperty(i32, wheel_distance)]
        #[qproperty(i32, move_interval)]
        #[qproperty(i32, move_distance)]
        #[qproperty(bool, unreadable)]
        #[qproperty(QString, title, cxx_name = "title", READ, CONSTANT)]
        #[qproperty(QString, go_text, cxx_name = "goText", READ, CONSTANT)]
        #[qproperty(QString, intro, cxx_name = "intro", READ, CONSTANT)]
        #[qproperty(QString, unmapped_label, cxx_name = "unmappedLabel", READ, CONSTANT)]
        #[qproperty(QString, unmapped_needed, cxx_name = "unmappedNeeded", READ, CONSTANT)]
        #[qproperty(QString, devices_title, cxx_name = "devicesTitle", READ, CONSTANT)]
        #[qproperty(QString, devices_intro, cxx_name = "devicesIntro", READ, CONSTANT)]
        #[qproperty(QString, not_connected, cxx_name = "notConnected", READ, CONSTANT)]
        #[qproperty(QString, name_unwritable, cxx_name = "nameUnwritable", READ, CONSTANT)]
        #[qproperty(QString, no_keyboards, cxx_name = "noKeyboards", READ, CONSTANT)]
        #[qproperty(QString, unreadable_text, cxx_name = "unreadableText", READ, CONSTANT)]
        #[qproperty(QString, refresh_text, cxx_name = "refreshText", READ, CONSTANT)]
        #[qproperty(QString, timings_title, cxx_name = "timingsTitle", READ, CONSTANT)]
        #[qproperty(QString, timings_intro, cxx_name = "timingsIntro", READ, CONSTANT)]
        #[qproperty(
            QString,
            tap_timeout_label,
            cxx_name = "tapTimeoutLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            hold_timeout_label,
            cxx_name = "holdTimeoutLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            one_shot_timeout_label,
            cxx_name = "oneShotTimeoutLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(QString, mouse_title, cxx_name = "mouseTitle", READ, CONSTANT)]
        #[qproperty(QString, mouse_intro, cxx_name = "mouseIntro", READ, CONSTANT)]
        #[qproperty(
            QString,
            wheel_interval_label,
            cxx_name = "wheelIntervalLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            wheel_distance_label,
            cxx_name = "wheelDistanceLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            move_interval_label,
            cxx_name = "moveIntervalLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            move_distance_label,
            cxx_name = "moveDistanceLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(QString, no_settings, cxx_name = "noSettings", READ, CONSTANT)]
        type PresetSettingsModel = super::PresetSettingsModelRust;

        /// Set `process-unmapped-keys`.
        #[qinvokable]
        fn change_unmapped_keys(self: Pin<&mut PresetSettingsModel>, on: bool);

        /// Leave the keyboard `name` alone, or stop doing so.
        #[qinvokable]
        fn exclude(self: Pin<&mut PresetSettingsModel>, name: &QString, excluded: bool);

        /// Set the timings of the tap-holds that have none of their own, in milliseconds.
        #[qinvokable]
        fn change_timings(self: Pin<&mut PresetSettingsModel>, tap: i32, hold: i32);

        /// Set how long a one-shot waits for the next key, in milliseconds.
        #[qinvokable]
        fn change_one_shot_timeout(self: Pin<&mut PresetSettingsModel>, timeout: i32);

        /// Set the interval and the distance of the wheel and the pointer keys that have none of their own, in
        /// milliseconds and in wheel units or pixels.
        #[qinvokable]
        fn change_mouse(
            self: Pin<&mut PresetSettingsModel>,
            wheel_interval: i32,
            wheel_distance: i32,
            move_interval: i32,
            move_distance: i32,
        );

        /// Read the machine's keyboards again.
        #[qinvokable]
        fn refresh(self: Pin<&mut PresetSettingsModel>);

        #[cxx_override]
        fn data(self: &PresetSettingsModel, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &PresetSettingsModel, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &PresetSettingsModel) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(
            self: &PresetSettingsModel,
            row: i32,
            column: i32,
            parent: &QModelIndex,
        ) -> QModelIndex;

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut PresetSettingsModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        #[inherit]
        unsafe fn begin_reset_model(self: Pin<&mut PresetSettingsModel>);

        #[inherit]
        unsafe fn end_reset_model(self: Pin<&mut PresetSettingsModel>);
    }

    impl cxx_qt::Threading for PresetSettingsModel {}
    impl cxx_qt::Initialize for PresetSettingsModel {}
}

// why: the flags are the page's own, each a property the QML binds to
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a property the QML binds to"
)]
pub struct PresetSettingsModelRust {
    available: bool,
    process_unmapped_keys: bool,
    unmapped_forced: bool,
    tap_timeout: i32,
    hold_timeout: i32,
    one_shot_timeout: i32,
    wheel_interval: i32,
    wheel_distance: i32,
    move_interval: i32,
    move_distance: i32,
    unreadable: bool,
    title: QString,
    go_text: QString,
    intro: QString,
    unmapped_label: QString,
    unmapped_needed: QString,
    devices_title: QString,
    devices_intro: QString,
    not_connected: QString,
    name_unwritable: QString,
    no_keyboards: QString,
    unreadable_text: QString,
    refresh_text: QString,
    timings_title: QString,
    timings_intro: QString,
    tap_timeout_label: QString,
    hold_timeout_label: QString,
    one_shot_timeout_label: QString,
    mouse_title: QString,
    mouse_intro: QString,
    wheel_interval_label: QString,
    wheel_distance_label: QString,
    move_interval_label: QString,
    move_distance_label: QString,
    no_settings: QString,
    /// The rows the session sent last.
    rows: Vec<KeyboardRow>,
    /// What a row with a note says: the keyboard is not connected, or its name cannot be written.
    not_connected_note: QString,
    unwritable_note: QString,
}

impl Default for PresetSettingsModelRust {
    fn default() -> Self {
        Self {
            available: false,
            process_unmapped_keys: false,
            unmapped_forced: false,
            tap_timeout: 0,
            hold_timeout: 1,
            one_shot_timeout: 500,
            wheel_interval: 1,
            wheel_distance: 1,
            move_interval: 1,
            move_distance: 1,
            unreadable: false,
            title: text(&Message::PagePresetSettings),
            go_text: text(&Message::GoPresetSettings),
            intro: text(&Message::PresetSettingsIntro),
            unmapped_label: text(&Message::ProcessUnmappedKeys),
            unmapped_needed: text(&Message::UnmappedKeysNeeded),
            devices_title: text(&Message::DevicesTitle),
            devices_intro: text(&Message::DevicesIntro),
            not_connected: text(&Message::DeviceNotConnected),
            name_unwritable: text(&Message::DeviceNameUnwritable),
            no_keyboards: text(&Message::NoKeyboards),
            unreadable_text: text(&Message::DevicesUnreadable),
            refresh_text: text(&Message::RefreshDevices),
            timings_title: text(&Message::TimingsTitle),
            timings_intro: text(&Message::TimingsIntro),
            tap_timeout_label: text(&Message::LabelTapTimeout),
            hold_timeout_label: text(&Message::LabelHoldTimeout),
            one_shot_timeout_label: text(&Message::LabelOneShotTimeout),
            mouse_title: text(&Message::MouseTitle),
            mouse_intro: text(&Message::MouseIntro),
            wheel_interval_label: text(&Message::LabelWheelInterval),
            wheel_distance_label: text(&Message::LabelWheelDistance),
            move_interval_label: text(&Message::LabelMoveInterval),
            move_distance_label: text(&Message::LabelMoveDistance),
            no_settings: text(&Message::NoPresetSettings),
            rows: Vec::new(),
            not_connected_note: text(&Message::DeviceNotConnected),
            unwritable_note: text(&Message::DeviceNameUnwritable),
        }
    }
}

fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

// why: the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self
#[expect(
    clippy::unused_self,
    reason = "the commands forward to the frontend's one session, the hub's, and a method Qt invokes has to take self"
)]
impl ffi::PresetSettingsModel {
    fn change_unmapped_keys(self: Pin<&mut Self>, on: bool) {
        hub::with(|session| session.set_unmapped_keys(on));
    }

    fn exclude(self: Pin<&mut Self>, name: &QString, excluded: bool) {
        let name = name.to_string();
        hub::with(|session| session.exclude_keyboard(name, excluded));
    }

    fn change_timings(self: Pin<&mut Self>, tap: i32, hold: i32) {
        if let (Ok(tap_timeout), Ok(hold_timeout)) = (u16::try_from(tap), u16::try_from(hold)) {
            let timings = TapHoldTimings {
                tap_timeout,
                hold_timeout,
            };
            hub::with(|session| session.set_tap_hold_timings(timings));
        }
    }

    fn change_one_shot_timeout(self: Pin<&mut Self>, timeout: i32) {
        if let Ok(timeout) = u16::try_from(timeout) {
            hub::with(|session| session.set_one_shot_timeout(timeout));
        }
    }

    fn change_mouse(
        self: Pin<&mut Self>,
        wheel_interval: i32,
        wheel_distance: i32,
        move_interval: i32,
        move_distance: i32,
    ) {
        let value = |n: i32| u16::try_from(n);
        if let (Ok(wheel_interval), Ok(wheel_distance), Ok(move_interval), Ok(move_distance)) = (
            value(wheel_interval),
            value(wheel_distance),
            value(move_interval),
            value(move_distance),
        ) {
            let timings = MouseTimings {
                wheel_interval,
                wheel_distance,
                move_interval,
                move_distance,
            };
            hub::with(|session| session.set_mouse_timings(timings));
        }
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
        match role - USER_ROLE {
            0 => QVariant::from(&QString::from(row.name.as_str())),
            1 => QVariant::from(&row.excluded),
            2 => QVariant::from(&row.connected),
            3 => QVariant::from(&row.excludable),
            4 => QVariant::from(&if !row.excludable {
                self.rust().unwritable_note.clone()
            } else if !row.connected {
                self.rust().not_connected_note.clone()
            } else {
                QString::default()
            }),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().rows.len()).unwrap_or(i32::MAX)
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

    /// Runs on the UI thread: the keyboards of the settings the session sent. The same names in the same order are told as
    /// changed rows, so the list keeps its boxes and focus; other names are a reset.
    fn show_rows(mut self: Pin<&mut Self>, rows: &[KeyboardRow]) {
        if self.rust().rows == *rows {
            return;
        }
        let same = self.rust().rows.len() == rows.len()
            && self
                .rust()
                .rows
                .iter()
                .zip(rows)
                .all(|(old, new)| old.name == new.name);
        if same {
            self.as_mut().rust_mut().rows = rows.to_vec();
            let last = i32::try_from(rows.len()).unwrap_or(i32::MAX) - 1;
            if last >= 0 {
                let root = QModelIndex::default();
                let (first, last) = (self.index(0, 0, &root), self.index(last, 0, &root));
                self.as_mut().data_changed(&first, &last, &QList::default());
            }
        } else {
            // SAFETY: called on this model's own QObject from the Qt thread that runs the queued call; the rows are
            // replaced only between `begin_reset_model` and `end_reset_model`, so Qt sees one bracketed change.
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().rows = rows.to_vec();
            // SAFETY: closes the `begin_reset_model` above on the same QObject and thread.
            unsafe { self.as_mut().end_reset_model() };
        }
    }

    /// Runs on the UI thread: one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: Event) {
        let Event::PresetSettings(view) = event else {
            return;
        };
        if let Some(view) = view {
            self.as_mut().set_available(true);
            self.as_mut()
                .set_process_unmapped_keys(view.process_unmapped_keys);
            self.as_mut().set_unmapped_forced(view.unmapped_keys_forced);
            self.as_mut()
                .set_tap_timeout(i32::from(view.tap_hold.tap_timeout));
            self.as_mut()
                .set_hold_timeout(i32::from(view.tap_hold.hold_timeout));
            self.as_mut()
                .set_one_shot_timeout(i32::from(view.one_shot_timeout));
            self.as_mut()
                .set_wheel_interval(i32::from(view.mouse.wheel_interval));
            self.as_mut()
                .set_wheel_distance(i32::from(view.mouse.wheel_distance));
            self.as_mut()
                .set_move_interval(i32::from(view.mouse.move_interval));
            self.as_mut()
                .set_move_distance(i32::from(view.mouse.move_distance));
            self.as_mut().set_unreadable(view.keyboards_unreadable);
            self.show_rows(&view.keyboards);
        } else {
            self.as_mut().set_available(false);
            self.show_rows(&[]);
        }
    }
}

impl cxx_qt::Initialize for ffi::PresetSettingsModel {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| {
            if !matches!(event, Event::PresetSettings(_)) {
                return true;
            }
            let event = event.clone();
            // a failed queue means the object is gone, and with it the window: the hub drops this listener
            object.queue(move |object| object.hear(event)).is_ok()
        });
    }
}
