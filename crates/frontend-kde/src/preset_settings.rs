//! The preset settings page's `QObject` (#31): the settings of the shown preset, and the machine's keyboards as a
//! `QAbstractListModel`, a row each, converted for the QML; the user's changes are forwarded to the session (ADR 0008).
//! What a setting does, which keyboards can be left alone and what a change restarts are core's and the session's; this
//! decides nothing. The page's words are constant properties, so the page holds no sentence (ADR 0011).

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant,
};
use kanata_gui_core::defcfg_options::{self, DefcfgOptions, DetectMode, RepeatRate};
use kanata_gui_core::text::Message;
use kanata_gui_session::{
    ChordChange, Event, KeyboardRow, MouseTimings, SequenceChange, SequenceInputMode,
    TapHoldTimings,
};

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
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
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
        /// keyboards could not be read. `chordsMinIdle` is the chords' idle time (#43) and `concurrentTapHold` whether
        /// the preset's chords lock concurrent-tap-hold on. `sequenceTimeout` and `sequenceMode` (a row of
        /// `sequenceModes`) are the leader sequences' (#70). The rest are the page's words.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(bool, available)]
        #[qproperty(bool, process_unmapped_keys)]
        #[qproperty(bool, unmapped_forced)]
        #[qproperty(i32, tap_timeout)]
        #[qproperty(i32, hold_timeout)]
        #[qproperty(i32, one_shot_timeout)]
        #[qproperty(i32, chords_min_idle)]
        #[qproperty(i32, sequence_timeout)]
        #[qproperty(i32, sequence_mode)]
        #[qproperty(
            QString,
            sequence_timeout_label,
            cxx_name = "sequenceTimeoutLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            sequence_mode_label,
            cxx_name = "sequenceModeLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QStringList,
            sequence_modes,
            cxx_name = "sequenceModes",
            READ,
            CONSTANT
        )]
        #[qproperty(bool, concurrent_tap_hold)]
        #[qproperty(
            QString,
            chords_min_idle_label,
            cxx_name = "chordsMinIdleLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            chords_min_idle_hint,
            cxx_name = "chordsMinIdleHint",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            concurrent_label,
            cxx_name = "concurrentLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(QString, concurrent_hint, cxx_name = "concurrentHint", READ, CONSTANT)]
        #[qproperty(i32, wheel_interval)]
        #[qproperty(i32, wheel_distance)]
        #[qproperty(i32, move_interval)]
        #[qproperty(i32, move_distance)]
        #[qproperty(bool, unreadable)]
        #[qproperty(bool, continue_no_devs)]
        #[qproperty(i32, detect_mode)]
        #[qproperty(bool, block_unmapped)]
        #[qproperty(i32, rapid_event_delay)]
        #[qproperty(bool, hardware_repeat)]
        #[qproperty(bool, x11_repeat)]
        #[qproperty(i32, x11_delay)]
        #[qproperty(i32, x11_rate)]
        #[qproperty(QString, raw_text)]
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
        #[qproperty(QString, defcfg_title, cxx_name = "defcfgTitle", READ, CONSTANT)]
        #[qproperty(QString, defcfg_intro, cxx_name = "defcfgIntro", READ, CONSTANT)]
        #[qproperty(
            QString,
            continue_no_devs_label,
            cxx_name = "continueNoDevsLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            detect_mode_label,
            cxx_name = "detectModeLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(QString, detect_default, cxx_name = "detectDefault", READ, CONSTANT)]
        #[qproperty(
            QString,
            detect_keyboard_only,
            cxx_name = "detectKeyboardOnly",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            detect_keyboard_mice,
            cxx_name = "detectKeyboardMice",
            READ,
            CONSTANT
        )]
        #[qproperty(QString, detect_any, cxx_name = "detectAny", READ, CONSTANT)]
        #[qproperty(
            QString,
            block_unmapped_label,
            cxx_name = "blockUnmappedLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            rapid_event_delay_label,
            cxx_name = "rapidEventDelayLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(
            QString,
            hardware_repeat_label,
            cxx_name = "hardwareRepeatLabel",
            READ,
            CONSTANT
        )]
        #[qproperty(QString, x11_repeat_label, cxx_name = "x11RepeatLabel", READ, CONSTANT)]
        #[qproperty(QString, x11_delay_label, cxx_name = "x11DelayLabel", READ, CONSTANT)]
        #[qproperty(QString, x11_rate_label, cxx_name = "x11RateLabel", READ, CONSTANT)]
        #[qproperty(QString, raw_title, cxx_name = "rawTitle", READ, CONSTANT)]
        #[qproperty(QString, raw_intro, cxx_name = "rawIntro", READ, CONSTANT)]
        #[qproperty(QString, raw_set_text, cxx_name = "rawSetText", READ, CONSTANT)]
        #[qproperty(QString, raw_unset, cxx_name = "rawUnset", READ, CONSTANT)]
        #[qproperty(QString, x11_note, cxx_name = "x11Note", READ, CONSTANT)]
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

        /// Set the chords' idle time, in milliseconds (#43).
        #[qinvokable]
        fn change_chords_min_idle(self: Pin<&mut PresetSettingsModel>, ms: i32);

        /// Set the leader sequences' timeout, in milliseconds (#70).
        #[qinvokable]
        fn change_sequence_timeout(self: Pin<&mut PresetSettingsModel>, ms: i32);

        /// Set what a leader sequence does with the keys typed into it: the row `mode` of `sequenceModes`.
        #[qinvokable]
        fn change_sequence_mode(self: Pin<&mut PresetSettingsModel>, mode: i32);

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
        /// Keep running when kanata finds no keyboard.
        #[qinvokable]
        fn change_continue_no_devs(self: Pin<&mut PresetSettingsModel>, on: bool);

        /// Which devices kanata grabs when none is named: 0 is kanata's choice, 1 to 3 the modes in order.
        #[qinvokable]
        fn change_detect_mode(self: Pin<&mut PresetSettingsModel>, mode: i32);

        /// Make every key the layout does not have do nothing.
        #[qinvokable]
        fn change_block_unmapped(self: Pin<&mut PresetSettingsModel>, on: bool);

        /// Set the pause after rapid events, in milliseconds.
        #[qinvokable]
        fn change_rapid_event_delay(self: Pin<&mut PresetSettingsModel>, delay: i32);

        /// Pass on the key repeat the keyboard or the system makes, or drop it.
        #[qinvokable]
        fn change_hardware_repeat(self: Pin<&mut PresetSettingsModel>, on: bool);

        /// Have kanata set the X11 key repeat when it starts, or not.
        #[qinvokable]
        fn change_x11_repeat(self: Pin<&mut PresetSettingsModel>, on: bool, delay: i32, rate: i32);

        /// Take the other options as written in the box, one option and its value per line. The answer is why they are
        /// refused, or empty when they were taken.
        #[qinvokable]
        fn change_raw(self: Pin<&mut PresetSettingsModel>, lines: &QString) -> QString;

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
    chords_min_idle: i32,
    sequence_timeout: i32,
    sequence_mode: i32,
    sequence_timeout_label: QString,
    sequence_mode_label: QString,
    sequence_modes: QStringList,
    concurrent_tap_hold: bool,
    chords_min_idle_label: QString,
    chords_min_idle_hint: QString,
    concurrent_label: QString,
    concurrent_hint: QString,
    wheel_interval: i32,
    wheel_distance: i32,
    move_interval: i32,
    move_distance: i32,
    unreadable: bool,
    continue_no_devs: bool,
    detect_mode: i32,
    block_unmapped: bool,
    rapid_event_delay: i32,
    hardware_repeat: bool,
    x11_repeat: bool,
    x11_delay: i32,
    x11_rate: i32,
    raw_text: QString,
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
    defcfg_title: QString,
    defcfg_intro: QString,
    continue_no_devs_label: QString,
    detect_mode_label: QString,
    detect_default: QString,
    detect_keyboard_only: QString,
    detect_keyboard_mice: QString,
    detect_any: QString,
    block_unmapped_label: QString,
    rapid_event_delay_label: QString,
    hardware_repeat_label: QString,
    x11_repeat_label: QString,
    x11_delay_label: QString,
    x11_rate_label: QString,
    raw_title: QString,
    raw_intro: QString,
    raw_set_text: QString,
    raw_unset: QString,
    x11_note: QString,
    /// The other `defcfg` options the session sent last, which a change starts from.
    options: DefcfgOptions,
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
            chords_min_idle: 5,
            sequence_timeout: 1000,
            sequence_mode: 0,
            sequence_timeout_label: text(&Message::LabelSequenceTimeout),
            sequence_mode_label: text(&Message::LabelSequenceInputMode),
            sequence_modes: SequenceInputMode::ALL
                .iter()
                .map(|mode| text(&mode_message(*mode)))
                .collect(),
            concurrent_tap_hold: false,
            chords_min_idle_label: text(&Message::LabelChordsMinIdle),
            chords_min_idle_hint: text(&Message::ChordsMinIdleHint),
            concurrent_label: text(&Message::ConcurrentTapHold),
            concurrent_hint: text(&Message::ConcurrentTapHoldHint),
            wheel_interval: 1,
            wheel_distance: 1,
            move_interval: 1,
            move_distance: 1,
            unreadable: false,
            continue_no_devs: false,
            detect_mode: 0,
            block_unmapped: false,
            rapid_event_delay: i32::from(defcfg_options::RAPID_EVENT_DELAY),
            hardware_repeat: true,
            x11_repeat: false,
            x11_delay: 400,
            x11_rate: 50,
            raw_text: QString::default(),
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
            defcfg_title: text(&Message::DefcfgTitle),
            defcfg_intro: text(&Message::DefcfgIntro),
            continue_no_devs_label: text(&Message::LabelContinueNoDevs),
            detect_mode_label: text(&Message::LabelDetectMode),
            detect_default: text(&Message::DetectModeDefault),
            detect_keyboard_only: text(&Message::DetectKeyboardOnly),
            detect_keyboard_mice: text(&Message::DetectKeyboardMice),
            detect_any: text(&Message::DetectAny),
            block_unmapped_label: text(&Message::LabelBlockUnmapped),
            rapid_event_delay_label: text(&Message::LabelRapidEventDelay),
            hardware_repeat_label: text(&Message::LabelHardwareRepeat),
            x11_repeat_label: text(&Message::LabelX11Repeat),
            x11_delay_label: text(&Message::LabelX11Delay),
            x11_rate_label: text(&Message::LabelX11Rate),
            raw_title: text(&Message::RawOptionsTitle),
            raw_intro: text(&Message::RawOptionsIntro),
            raw_set_text: text(&Message::RawOptionsSet),
            raw_unset: text(&Message::RawOptionsUnset),
            x11_note: text(&Message::X11RepeatNote),
            options: DefcfgOptions::default(),
            rows: Vec::new(),
            not_connected_note: text(&Message::DeviceNotConnected),
            unwritable_note: text(&Message::DeviceNameUnwritable),
        }
    }
}

fn text(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

/// What an input mode of the leader sequences is called in the list.
const fn mode_message(mode: SequenceInputMode) -> Message {
    match mode {
        SequenceInputMode::HiddenSuppressed => Message::SequenceModeHidden,
        SequenceInputMode::VisibleBackspaced => Message::SequenceModeVisible,
        SequenceInputMode::HiddenDelayType => Message::SequenceModeDelay,
    }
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

    fn change_chords_min_idle(self: Pin<&mut Self>, ms: i32) {
        if let Ok(ms) = u16::try_from(ms) {
            hub::with(|session| session.change_chord(ChordChange::MinIdle(ms)));
        }
    }

    fn change_sequence_timeout(self: Pin<&mut Self>, ms: i32) {
        if let Ok(ms) = u16::try_from(ms) {
            hub::with(|session| session.change_sequence(SequenceChange::Timeout(ms)));
        }
    }

    fn change_sequence_mode(self: Pin<&mut Self>, mode: i32) {
        let mode = usize::try_from(mode)
            .ok()
            .and_then(|at| SequenceInputMode::ALL.get(at).copied());
        if let Some(mode) = mode {
            hub::with(|session| session.change_sequence(SequenceChange::InputMode(mode)));
        }
    }

    /// Sends the options as they were last told, changed by `change`.
    fn change_options(&self, change: impl FnOnce(&mut DefcfgOptions)) {
        let mut options = self.rust().options.clone();
        change(&mut options);
        hub::with(|session| session.set_defcfg_options(options));
    }

    fn change_continue_no_devs(self: Pin<&mut Self>, on: bool) {
        self.change_options(|o| o.continue_if_no_devs_found = on);
    }

    fn change_detect_mode(self: Pin<&mut Self>, mode: i32) {
        let mode = usize::try_from(mode)
            .ok()
            .and_then(|at| at.checked_sub(1))
            .and_then(|at| DetectMode::ALL.get(at).copied());
        self.change_options(|o| o.device_detect_mode = mode);
    }

    fn change_block_unmapped(self: Pin<&mut Self>, on: bool) {
        self.change_options(|o| o.block_unmapped_keys = on);
    }

    fn change_rapid_event_delay(self: Pin<&mut Self>, delay: i32) {
        if let Ok(delay) = u16::try_from(delay) {
            self.change_options(|o| o.rapid_event_delay = delay);
        }
    }

    fn change_hardware_repeat(self: Pin<&mut Self>, on: bool) {
        self.change_options(|o| o.drop_hardware_repeat = !on);
    }

    fn change_x11_repeat(self: Pin<&mut Self>, on: bool, delay: i32, rate: i32) {
        if let (Ok(delay), Ok(rate)) = (u16::try_from(delay), u16::try_from(rate)) {
            self.change_options(|o| o.x11_repeat = on.then_some(RepeatRate { delay, rate }));
        }
    }

    fn change_raw(self: Pin<&mut Self>, lines: &QString) -> QString {
        match defcfg_options::parse_raw(&lines.to_string()) {
            Ok(raw) => {
                self.change_options(|o| o.raw = raw);
                QString::default()
            }
            Err(refused) => text(&refused.message()),
        }
    }

    fn change_mouse(
        self: Pin<&mut Self>,
        wheel_interval: i32,
        wheel_distance: i32,
        move_interval: i32,
        move_distance: i32,
    ) {
        if let (Ok(wheel_interval), Ok(wheel_distance), Ok(move_interval), Ok(move_distance)) = (
            u16::try_from(wheel_interval),
            u16::try_from(wheel_distance),
            u16::try_from(move_interval),
            u16::try_from(move_distance),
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
                .set_chords_min_idle(i32::from(view.chords_min_idle));
            self.as_mut()
                .set_concurrent_tap_hold(view.concurrent_tap_hold());
            self.as_mut()
                .set_sequence_timeout(i32::from(view.sequence_timeout));
            let mode = SequenceInputMode::ALL
                .iter()
                .position(|mode| *mode == view.sequence_input_mode)
                .and_then(|at| i32::try_from(at).ok())
                .unwrap_or(0);
            self.as_mut().set_sequence_mode(mode);
            self.as_mut()
                .set_wheel_interval(i32::from(view.mouse.wheel_interval));
            self.as_mut()
                .set_wheel_distance(i32::from(view.mouse.wheel_distance));
            self.as_mut()
                .set_move_interval(i32::from(view.mouse.move_interval));
            self.as_mut()
                .set_move_distance(i32::from(view.mouse.move_distance));
            self.as_mut().set_unreadable(view.keyboards_unreadable);
            let options = &view.defcfg;
            self.as_mut()
                .set_continue_no_devs(options.continue_if_no_devs_found);
            self.as_mut().set_detect_mode(
                options
                    .device_detect_mode
                    .and_then(|mode| DetectMode::ALL.iter().position(|m| *m == mode))
                    .map_or(0, |at| i32::try_from(at + 1).unwrap_or(0)),
            );
            self.as_mut()
                .set_block_unmapped(options.block_unmapped_keys);
            self.as_mut()
                .set_rapid_event_delay(i32::from(options.rapid_event_delay));
            self.as_mut()
                .set_hardware_repeat(!options.drop_hardware_repeat);
            self.as_mut().set_x11_repeat(options.x11_repeat.is_some());
            if let Some(rate) = options.x11_repeat {
                self.as_mut().set_x11_delay(i32::from(rate.delay));
                self.as_mut().set_x11_rate(i32::from(rate.rate));
            }
            self.as_mut().set_raw_text(QString::from(
                defcfg_options::raw_text(&options.raw).as_str(),
            ));
            self.as_mut().rust_mut().options = options.clone();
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
