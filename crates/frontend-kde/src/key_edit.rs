//! The key edit panel (#19) as a `QObject`, for the Keyboard page: core's [`Panel`] open on one key of the keyboard view
//! the session sent last, or on a chord (#43), its state converted for the QML, and the change it gives forwarded to the
//! session (ADR 0008). The keys of a new chord are picked first, with core's [`Picker`]. Every decision is the panel's
//! and the picker's: this converts rows and names and decides nothing.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use kanata_gui_core::chords::Picker;
use kanata_gui_core::key_edit::{
    HoldChoice, Kind, MODIFIERS, Outcome, Panel, button_message, direction_message, variant_message,
};
use kanata_gui_core::preset::{
    MACRO_MAX_DELAY_MS, MOUSE_MAX_DISTANCE, MouseButton, MouseDirection, TapHoldVariant,
};
use kanata_gui_core::text::Message;
use kanata_gui_session::{Event, KeyboardView, Recording, Session};

use crate::hub;
use crate::text::qt;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The panel on one key of the shown layer, in finished words. `opened`: the panel is open on a key; it closes when
        /// the key or its layer is no longer shown. The key's `keyLabel`, `kanataName` and the shown layer's `layerName`.
        /// `kindNames` lists the actions offered, `kindKeys` a name of the frontend's own for each (an `objectName` part), and
        /// `kind` is the row of the chosen one; `wantsKey`, `wantsModifiers`,
        /// `wantsLayer` and `resets` say what the chosen one needs. `output` is the output key picked, or the words for
        /// none; `modifierNames` the modifiers, `held` a bit per row of those held. `targetNames` the layers a layer action
        /// can point at, `target` the row of the chosen one (-1 for none). `resetNote` what the reset does on this layer.
        /// `canAccept`: the choice is complete. For a tap-hold (`tapHold`): `variantNames` and the row `variant` of the chosen
        /// one, `holdNames` what it can hold and the row `hold` of the chosen one, `wantsHoldModifier` and the row
        /// `holdModifier` of `modifierNames`, the `tapTimeout` and `holdTimeout` it gets in ms, whether the key has
        /// timings of its own (`ownTimings`), and the words of its fields (`label*`, `resetTimings`). A one-shot (`oneShot`, #34) uses
        /// `holdNames`, `hold`, `wantsHoldModifier` and `holdModifier` for what it gives the next key, and has its
        /// `oneShotTimeout` in ms. A Unicode action (`unicodeKind`, #41) has the character typed in (`unicodeText`) and its code
        /// (`unicodeCode`), what it needs from the application (`unicodeLimitation`) and its label. A mouse button
        /// (`mouseButtonKind`, #42) has `buttonNames` and the row `button`; a wheel or pointer action (`pointerKind`) has
        /// `directionNames` and the row `direction`, and the `mouseInterval` in ms and `mouseDistance` it gets, at most
        /// `maxMouseDistance`; `ownTimings` and `resetTimings` count them too.
        /// A tap-hold also has `priorIdle`, the time in ms typing must have paused for it to be a hold (0 is off; #68), and
        /// `labelPriorIdle`. A tap-dance (`tapDance`, #71) uses the steps of a macro, with no delays (`hasDelays`), and has its
        /// `danceTimeout` in ms; a caps-word (`capsWord`) has `capsToggle` and its `capsTimeout` in ms.
        /// `title` is the panel's: it changes a key, a chord (#43) or a leader sequence (#70). While the keys of a new chord
        /// or sequence (`pickingSequence`) are picked on the keyboard (`picking`), `picked` says them and `pickReady`
        /// whether there are enough to choose the action.
        /// For a macro or a tap-dance (`macroKind`): `stepNames` the steps in words and their number (`stepCount`), the `delay` the next delay step gets and the longest one (`maxDelay`),
        /// whether the macro is full (`macroFull`) and a key can be added (`canAddKey`), its limits in words
        /// (`macroLimits`) and the words of its fields. Its steps can be recorded by typing them (#69, ADR 0034): while
        /// kanata stops (`recordPausing`, with `recordPausingText`) and then while the keys are read (`recording`, with
        /// `recordingNote`); `recordText` and `stopRecordText` are the button's words.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, opened)]
        #[qproperty(QString, key_label)]
        #[qproperty(QString, kanata_name)]
        #[qproperty(QString, layer_name)]
        #[qproperty(QStringList, kind_names)]
        #[qproperty(QStringList, kind_keys)]
        #[qproperty(i32, kind)]
        #[qproperty(bool, wants_key)]
        #[qproperty(bool, wants_modifiers)]
        #[qproperty(bool, wants_layer)]
        #[qproperty(bool, resets)]
        #[qproperty(QString, output)]
        #[qproperty(QStringList, modifier_names)]
        #[qproperty(i32, held)]
        #[qproperty(QStringList, target_names)]
        #[qproperty(i32, target)]
        #[qproperty(QString, reset_note)]
        #[qproperty(bool, can_accept)]
        #[qproperty(bool, tap_hold)]
        #[qproperty(QStringList, variant_names)]
        #[qproperty(i32, variant)]
        #[qproperty(QStringList, hold_names)]
        #[qproperty(i32, hold)]
        #[qproperty(bool, wants_hold_modifier)]
        #[qproperty(i32, hold_modifier)]
        #[qproperty(i32, tap_timeout)]
        #[qproperty(i32, hold_timeout)]
        #[qproperty(bool, own_timings)]
        #[qproperty(QString, label_variant)]
        #[qproperty(QString, label_tap_key)]
        #[qproperty(QString, label_hold)]
        #[qproperty(QString, label_hold_modifier)]
        #[qproperty(QString, label_tap_timeout)]
        #[qproperty(QString, label_hold_timeout)]
        #[qproperty(QString, reset_timings)]
        #[qproperty(bool, macro_kind)]
        #[qproperty(QStringList, step_names)]
        #[qproperty(i32, step_count)]
        #[qproperty(i32, delay)]
        #[qproperty(i32, max_delay)]
        #[qproperty(bool, macro_full)]
        #[qproperty(bool, can_add_key)]
        #[qproperty(QString, macro_limits)]
        #[qproperty(QString, label_steps)]
        #[qproperty(QString, no_steps)]
        #[qproperty(QString, add_key)]
        #[qproperty(QString, add_delay)]
        #[qproperty(QString, label_delay)]
        #[qproperty(QString, move_up)]
        #[qproperty(QString, move_down)]
        #[qproperty(QString, change_step_text)]
        #[qproperty(QString, remove_step_text)]
        #[qproperty(i32, prior_idle)]
        #[qproperty(QString, label_prior_idle)]
        #[qproperty(bool, tap_dance)]
        #[qproperty(bool, has_delays)]
        #[qproperty(i32, dance_timeout)]
        #[qproperty(QString, label_dance_timeout)]
        #[qproperty(bool, caps_word)]
        #[qproperty(bool, caps_toggle)]
        #[qproperty(i32, caps_timeout)]
        #[qproperty(QString, label_caps_timeout)]
        #[qproperty(QString, caps_toggle_text)]
        #[qproperty(bool, one_shot)]
        #[qproperty(i32, one_shot_timeout)]
        #[qproperty(QString, label_one_shot_effect)]
        #[qproperty(QString, label_one_shot_timeout)]
        #[qproperty(bool, unicode_kind)]
        #[qproperty(QString, unicode_text)]
        #[qproperty(QString, unicode_code)]
        #[qproperty(QString, label_unicode)]
        #[qproperty(QString, unicode_limitation)]
        #[qproperty(bool, mouse_button_kind)]
        #[qproperty(bool, pointer_kind)]
        #[qproperty(QStringList, button_names)]
        #[qproperty(i32, button)]
        #[qproperty(QStringList, direction_names)]
        #[qproperty(i32, direction)]
        #[qproperty(i32, mouse_interval)]
        #[qproperty(i32, mouse_distance)]
        #[qproperty(i32, max_mouse_distance)]
        #[qproperty(QString, label_mouse_button)]
        #[qproperty(QString, label_mouse_direction)]
        #[qproperty(QString, label_mouse_interval)]
        #[qproperty(QString, label_mouse_distance)]
        #[qproperty(QString, title)]
        #[qproperty(bool, picking)]
        #[qproperty(QString, picked)]
        #[qproperty(bool, pick_ready)]
        #[qproperty(bool, picking_sequence)]
        #[qproperty(bool, recording)]
        #[qproperty(bool, record_pausing)]
        #[qproperty(QString, record_text)]
        #[qproperty(QString, stop_record_text)]
        #[qproperty(QString, record_pausing_text)]
        #[qproperty(QString, recording_note)]
        type KeyEditor = super::KeyEditorRust;

        /// Start recording the macro's steps by typing them (kanata stops meanwhile), or end the recording.
        #[qinvokable]
        fn record(self: Pin<&mut KeyEditor>, on: bool);

        /// While recording, the key with native scan code `scan_code` (the XKB keycode) went down; whether it made a step.
        #[qinvokable]
        fn record_press(self: Pin<&mut KeyEditor>, scan_code: i32) -> bool;

        /// While recording, the key with native scan code `scan_code` went up; whether it made a step.
        #[qinvokable]
        fn record_release(self: Pin<&mut KeyEditor>, scan_code: i32) -> bool;

        /// Open the panel on the leader sequence of the row `row` of the sequences' list; false when there is none.
        #[qinvokable]
        fn open_sequence(self: Pin<&mut KeyEditor>, row: i32) -> bool;

        /// Start picking the keys of a new leader sequence on the keyboard, in order.
        #[qinvokable]
        fn start_sequence(self: Pin<&mut KeyEditor>);

        /// Open the panel on the chord of the row `row` of the chords' list; false when the view has none there.
        #[qinvokable]
        fn open_chord(self: Pin<&mut KeyEditor>, row: i32) -> bool;

        /// Start picking the keys of a new chord on the keyboard.
        #[qinvokable]
        fn start_chord(self: Pin<&mut KeyEditor>);

        /// Click the key with evdev `code` while picking: it is taken in, or out again; false when it cannot be.
        #[qinvokable]
        fn click_key(self: Pin<&mut KeyEditor>, code: i32) -> bool;

        /// Stop picking and open the panel on the new chord or sequence of the keys picked; false while there are not
        /// enough.
        #[qinvokable]
        fn pick_done(self: Pin<&mut KeyEditor>) -> bool;

        /// Stop picking and add nothing.
        #[qinvokable]
        fn cancel_pick(self: Pin<&mut KeyEditor>);

        /// Open the panel on the key with evdev `code`; false when the keyboard view cannot change it.
        #[qinvokable]
        fn open_key(self: Pin<&mut KeyEditor>, code: i32) -> bool;

        /// Choose the action of the row `row` of `kindNames`.
        #[qinvokable]
        fn choose_kind(self: Pin<&mut KeyEditor>, row: i32);

        /// Pick the output key with evdev `code`, from the on-screen keyboard.
        #[qinvokable]
        fn pick(self: Pin<&mut KeyEditor>, code: i32) -> bool;

        /// Pick the output key that was pressed, by its native scan code (the XKB keycode); false for none.
        #[qinvokable]
        fn press(self: Pin<&mut KeyEditor>, scan_code: i32) -> bool;

        /// Hold the modifier of the row `row` of `modifierNames`, or not.
        #[qinvokable]
        fn toggle(self: Pin<&mut KeyEditor>, row: i32);

        /// Point the layer action at the layer of the row `row` of `targetNames`.
        #[qinvokable]
        fn choose_target(self: Pin<&mut KeyEditor>, row: i32);

        /// Choose the tap-hold variant of the row `row` of `variantNames`.
        #[qinvokable]
        fn choose_variant(self: Pin<&mut KeyEditor>, row: i32);

        /// Choose what the tap-hold holds, the row `row` of `holdNames`.
        #[qinvokable]
        fn choose_hold(self: Pin<&mut KeyEditor>, row: i32);

        /// Hold the modifier of the row `row` of `modifierNames`.
        #[qinvokable]
        fn choose_hold_modifier(self: Pin<&mut KeyEditor>, row: i32);

        /// Give the tap-hold its own tap repeat timeout, in ms.
        #[qinvokable]
        fn set_tap_timeout_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Give the tap-hold its own hold timeout, in ms.
        #[qinvokable]
        fn set_hold_timeout_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Give the one-shot its own timeout, in ms.
        #[qinvokable]
        fn set_one_shot_timeout_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Wait for typing to pause this many ms before the tap-hold can be a hold; 0 turns it off.
        #[qinvokable]
        fn set_prior_idle_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Give the tap-dance its own timeout, in ms.
        #[qinvokable]
        fn set_dance_timeout_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Have pressing the caps-word again end it, or not.
        #[qinvokable]
        fn set_caps_toggle_on(self: Pin<&mut KeyEditor>, on: bool);

        /// Give the caps-word its own timeout, in ms.
        #[qinvokable]
        fn set_caps_timeout_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Type in the Unicode character, as itself or as `U+` and its code.
        #[qinvokable]
        fn type_unicode(self: Pin<&mut KeyEditor>, text: &QString);

        /// Choose the mouse button of the row `row` of `buttonNames`.
        #[qinvokable]
        fn choose_button(self: Pin<&mut KeyEditor>, row: i32);

        /// Choose the direction of the row `row` of `directionNames`.
        #[qinvokable]
        fn choose_direction(self: Pin<&mut KeyEditor>, row: i32);

        /// Give the wheel or pointer action its own interval, in ms.
        #[qinvokable]
        fn set_mouse_interval_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Give the wheel or pointer action its own distance.
        #[qinvokable]
        fn set_mouse_distance_units(self: Pin<&mut KeyEditor>, units: i32);

        /// Give the key the preset's or the default timings again.
        #[qinvokable]
        fn use_preset_timings(self: Pin<&mut KeyEditor>);

        /// Give the next delay step of a macro `ms` milliseconds.
        #[qinvokable]
        fn set_delay_ms(self: Pin<&mut KeyEditor>, ms: i32);

        /// Add the output key, with the modifiers held, as the macro's last step.
        #[qinvokable]
        fn add_key_step(self: Pin<&mut KeyEditor>);

        /// Add a delay as the macro's last step.
        #[qinvokable]
        fn add_delay_step(self: Pin<&mut KeyEditor>);

        /// Put the key or the delay now set in the step of the row `row` of `stepNames`.
        #[qinvokable]
        fn change_step(self: Pin<&mut KeyEditor>, row: i32);

        /// Move the step of the row `row` of `stepNames` one place earlier, or later.
        #[qinvokable]
        fn move_step(self: Pin<&mut KeyEditor>, row: i32, later: bool);

        /// Load the step of the row `row` of `stepNames` into the delay and key fields.
        #[qinvokable]
        fn select_step(self: Pin<&mut KeyEditor>, row: i32);

        /// Take the step of the row `row` of `stepNames` out of the macro.
        #[qinvokable]
        fn remove_step(self: Pin<&mut KeyEditor>, row: i32);

        /// Set the key's action on the shown layer, and close the panel.
        #[qinvokable]
        fn accept(self: Pin<&mut KeyEditor>);

        /// Close the panel and change nothing.
        #[qinvokable]
        fn cancel(self: Pin<&mut KeyEditor>);
    }

    impl cxx_qt::Threading for KeyEditor {}
    impl cxx_qt::Initialize for KeyEditor {}
}

// why: each bool backs its own Qt property, which QML binds to by name
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool backs its own Qt property, which QML binds to by name"
)]
pub struct KeyEditorRust {
    opened: bool,
    key_label: QString,
    kanata_name: QString,
    layer_name: QString,
    kind_names: QStringList,
    kind_keys: QStringList,
    kind: i32,
    wants_key: bool,
    wants_modifiers: bool,
    wants_layer: bool,
    resets: bool,
    output: QString,
    modifier_names: QStringList,
    held: i32,
    target_names: QStringList,
    target: i32,
    reset_note: QString,
    can_accept: bool,
    tap_hold: bool,
    variant_names: QStringList,
    variant: i32,
    hold_names: QStringList,
    hold: i32,
    wants_hold_modifier: bool,
    hold_modifier: i32,
    tap_timeout: i32,
    hold_timeout: i32,
    own_timings: bool,
    label_variant: QString,
    label_tap_key: QString,
    label_hold: QString,
    label_hold_modifier: QString,
    label_tap_timeout: QString,
    label_hold_timeout: QString,
    reset_timings: QString,
    macro_kind: bool,
    step_names: QStringList,
    step_count: i32,
    delay: i32,
    max_delay: i32,
    macro_full: bool,
    can_add_key: bool,
    macro_limits: QString,
    label_steps: QString,
    no_steps: QString,
    add_key: QString,
    add_delay: QString,
    label_delay: QString,
    move_up: QString,
    move_down: QString,
    change_step_text: QString,
    remove_step_text: QString,
    prior_idle: i32,
    label_prior_idle: QString,
    tap_dance: bool,
    has_delays: bool,
    dance_timeout: i32,
    label_dance_timeout: QString,
    caps_word: bool,
    caps_toggle: bool,
    caps_timeout: i32,
    label_caps_timeout: QString,
    caps_toggle_text: QString,
    one_shot: bool,
    one_shot_timeout: i32,
    label_one_shot_effect: QString,
    label_one_shot_timeout: QString,
    unicode_kind: bool,
    unicode_text: QString,
    unicode_code: QString,
    label_unicode: QString,
    unicode_limitation: QString,
    mouse_button_kind: bool,
    pointer_kind: bool,
    button_names: QStringList,
    button: i32,
    direction_names: QStringList,
    direction: i32,
    mouse_interval: i32,
    mouse_distance: i32,
    max_mouse_distance: i32,
    label_mouse_button: QString,
    label_mouse_direction: QString,
    label_mouse_interval: QString,
    label_mouse_distance: QString,
    /// The view the session sent last; none before the first.
    view: Option<KeyboardView>,
    /// The panel while it is open.
    panel: Option<Panel>,
    title: QString,
    picking: bool,
    picked: QString,
    pick_ready: bool,
    picking_sequence: bool,
    /// The keys of a new chord or leader sequence while they are picked.
    picker: Option<Picker>,
    /// A recording was asked for and not ended yet, so that ending the panel ends it, even before the session answers.
    record_asked: bool,
    recording: bool,
    record_pausing: bool,
    record_text: QString,
    stop_record_text: QString,
    record_pausing_text: QString,
    recording_note: QString,
}

impl Default for KeyEditorRust {
    fn default() -> Self {
        Self {
            opened: false,
            key_label: QString::default(),
            kanata_name: QString::default(),
            layer_name: QString::default(),
            kind_names: QStringList::default(),
            kind_keys: QStringList::default(),
            kind: -1,
            wants_key: false,
            wants_modifiers: false,
            wants_layer: false,
            resets: false,
            output: QString::default(),
            modifier_names: Panel::modifier_names().iter().map(words).collect(),
            held: 0,
            target_names: QStringList::default(),
            target: -1,
            reset_note: QString::default(),
            can_accept: false,
            tap_hold: false,
            variant_names: TapHoldVariant::ALL
                .iter()
                .map(|variant| words(&variant_message(*variant)))
                .collect(),
            variant: 0,
            hold_names: QStringList::default(),
            hold: 0,
            wants_hold_modifier: false,
            hold_modifier: 0,
            tap_timeout: 0,
            hold_timeout: 1,
            own_timings: false,
            label_variant: words(&Message::LabelVariant),
            label_tap_key: words(&Message::LabelTapKey),
            label_hold: words(&Message::LabelHold),
            label_hold_modifier: words(&Message::LabelHoldModifier),
            label_tap_timeout: words(&Message::LabelTapTimeout),
            label_hold_timeout: words(&Message::LabelHoldTimeout),
            reset_timings: words(&Message::ResetTimings),
            macro_kind: false,
            step_names: QStringList::default(),
            step_count: 0,
            delay: 100,
            max_delay: i32::from(MACRO_MAX_DELAY_MS),
            macro_full: false,
            can_add_key: false,
            macro_limits: words(&Panel::macro_limits()),
            label_steps: words(&Message::LabelMacroSteps),
            no_steps: words(&Message::MacroNoSteps),
            add_key: words(&Message::MacroAddKey),
            add_delay: words(&Message::MacroAddDelay),
            label_delay: words(&Message::LabelMacroDelay),
            move_up: words(&Message::MacroMoveUp),
            move_down: words(&Message::MacroMoveDown),
            change_step_text: words(&Message::MacroChangeStep),
            remove_step_text: words(&Message::MacroRemoveStep),
            prior_idle: 0,
            label_prior_idle: words(&Message::LabelPriorIdle),
            tap_dance: false,
            has_delays: true,
            dance_timeout: 1,
            label_dance_timeout: words(&Message::LabelTapDanceTimeout),
            caps_word: false,
            caps_toggle: false,
            caps_timeout: 1,
            label_caps_timeout: words(&Message::LabelCapsWordTimeout),
            caps_toggle_text: words(&Message::CapsWordToggle),
            one_shot: false,
            one_shot_timeout: 1,
            label_one_shot_effect: words(&Message::LabelOneShotEffect),
            label_one_shot_timeout: words(&Message::LabelOneShotTimeout),
            unicode_kind: false,
            unicode_text: QString::default(),
            unicode_code: QString::default(),
            label_unicode: words(&Message::LabelUnicodeCharacter),
            unicode_limitation: words(&Panel::unicode_limitation()),
            mouse_button_kind: false,
            pointer_kind: false,
            button_names: MouseButton::ALL
                .iter()
                .map(|button| words(&button_message(*button)))
                .collect(),
            button: 0,
            direction_names: MouseDirection::ALL
                .iter()
                .map(|direction| words(&direction_message(*direction)))
                .collect(),
            direction: 0,
            mouse_interval: 1,
            mouse_distance: 1,
            max_mouse_distance: i32::from(MOUSE_MAX_DISTANCE),
            label_mouse_button: words(&Message::LabelMouseButton),
            label_mouse_direction: words(&Message::LabelMouseDirection),
            label_mouse_interval: words(&Message::LabelWheelInterval),
            label_mouse_distance: words(&Message::LabelWheelDistance),
            view: None,
            panel: None,
            title: words(&Message::KeyEditTitle),
            picking: false,
            picked: QString::default(),
            pick_ready: false,
            picking_sequence: false,
            picker: None,
            record_asked: false,
            recording: false,
            record_pausing: false,
            record_text: words(&Message::RecordKeys),
            stop_record_text: words(&Message::StopRecording),
            record_pausing_text: words(&Message::RecordingPausing),
            recording_note: words(&Message::RecordingOn),
        }
    }
}

fn words(message: &Message) -> QString {
    QString::from(qt(message).as_str())
}

/// The frontend's own name of a kind, for the QML's object names (docs/frontends.md: enums, named at the edge).
const fn key(kind: Kind) -> &'static str {
    match kind {
        Kind::Key => "Key",
        Kind::KeyWithMods => "KeyWithMods",
        Kind::TapHold => "TapHold",
        Kind::Macro => "Macro",
        Kind::OneShot => "OneShot",
        Kind::TapDance => "TapDance",
        Kind::CapsWord => "CapsWord",
        Kind::Leader => "Leader",
        Kind::Unicode => "Unicode",
        Kind::MouseButton => "MouseButton",
        Kind::MouseWheel => "MouseWheel",
        Kind::MouseMove => "MouseMove",
        Kind::Disable => "Disable",
        Kind::LayerWhileHeld => "LayerWhileHeld",
        Kind::LayerSwitch => "LayerSwitch",
        Kind::Reset => "Reset",
    }
}

/// A row of a list as QML's int, -1 for none.
fn row(at: Option<usize>) -> i32 {
    at.and_then(|at| i32::try_from(at).ok()).unwrap_or(-1)
}

impl ffi::KeyEditor {
    fn open_key(mut self: Pin<&mut Self>, code: i32) -> bool {
        let panel = u16::try_from(code).ok().and_then(|code| {
            self.rust()
                .view
                .as_ref()
                .and_then(|view| Panel::open(view, code))
        });
        let opened = panel.is_some();
        self.as_mut().rust_mut().panel = panel;
        self.show();
        opened
    }

    fn choose_kind(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            let kind: Option<Kind> = usize::try_from(at)
                .ok()
                .and_then(|at| panel.editor.kinds.get(at).copied());
            if let Some(kind) = kind {
                panel.set_kind(kind);
            }
        });
    }

    fn pick(self: Pin<&mut Self>, code: i32) -> bool {
        let mut picked = false;
        self.change(|panel| picked = u16::try_from(code).is_ok_and(|code| panel.pick(code)));
        picked
    }

    fn press(self: Pin<&mut Self>, scan_code: i32) -> bool {
        let mut picked = false;
        self.change(|panel| picked = u32::try_from(scan_code).is_ok_and(|code| panel.press(code)));
        picked
    }

    fn toggle(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Some(modifier) = usize::try_from(at).ok().and_then(|at| MODIFIERS.get(at)) {
                panel.toggle(*modifier);
            }
        });
    }

    fn choose_variant(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Some(variant) = usize::try_from(at)
                .ok()
                .and_then(|at| TapHoldVariant::ALL.get(at))
            {
                panel.set_variant(*variant);
            }
        });
    }

    fn choose_hold(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            let hold: Option<HoldChoice> = usize::try_from(at)
                .ok()
                .and_then(|at| panel.editor.holds.get(at).copied());
            if let Some(hold) = hold {
                panel.set_hold(hold);
            }
        });
    }

    fn choose_hold_modifier(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Some(modifier) = usize::try_from(at).ok().and_then(|at| MODIFIERS.get(at)) {
                panel.set_hold_modifier(*modifier);
            }
        });
    }

    fn set_tap_timeout_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_tap_timeout(u16::try_from(ms).ok()));
    }

    fn set_hold_timeout_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_hold_timeout(u16::try_from(ms).ok()));
    }

    fn set_one_shot_timeout_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_one_shot_timeout(u16::try_from(ms).ok()));
    }

    fn set_prior_idle_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_prior_idle(u16::try_from(ms).unwrap_or(0)));
    }

    fn set_dance_timeout_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_dance_timeout(u16::try_from(ms).ok()));
    }

    fn set_caps_toggle_on(self: Pin<&mut Self>, on: bool) {
        self.change(|panel| panel.set_caps_toggle(on));
    }

    fn set_caps_timeout_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_caps_timeout(u16::try_from(ms).ok()));
    }

    fn type_unicode(self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        self.change(|panel| {
            panel.set_unicode_text(&text);
        });
    }

    fn choose_button(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Some(button) = usize::try_from(at)
                .ok()
                .and_then(|at| MouseButton::ALL.get(at))
            {
                panel.set_button(*button);
            }
        });
    }

    fn choose_direction(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Some(direction) = usize::try_from(at)
                .ok()
                .and_then(|at| MouseDirection::ALL.get(at))
            {
                panel.set_direction(*direction);
            }
        });
    }

    fn set_mouse_interval_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_mouse_interval(u16::try_from(ms).ok()));
    }

    fn set_mouse_distance_units(self: Pin<&mut Self>, units: i32) {
        self.change(|panel| panel.set_mouse_distance(u16::try_from(units).ok()));
    }

    fn use_preset_timings(self: Pin<&mut Self>) {
        self.change(|panel| {
            panel.set_tap_timeout(None);
            panel.set_hold_timeout(None);
            panel.set_prior_idle(0);
            panel.set_one_shot_timeout(None);
            panel.set_dance_timeout(None);
            panel.set_caps_timeout(None);
            panel.clear_mouse_timings();
        });
    }

    fn set_delay_ms(self: Pin<&mut Self>, ms: i32) {
        self.change(|panel| panel.set_delay(u16::try_from(ms).unwrap_or(u16::MAX)));
    }

    fn record(mut self: Pin<&mut Self>, on: bool) {
        let asked = self.rust().record_asked;
        if on {
            hub::with(Session::start_recording);
        } else if asked {
            hub::with(Session::stop_recording);
        }
        self.as_mut().rust_mut().record_asked = on;
        if let Some(panel) = self.as_mut().rust_mut().panel.as_mut() {
            panel.reset_recorder();
        }
    }

    fn record_press(self: Pin<&mut Self>, scan_code: i32) -> bool {
        if !self.rust().recording {
            return false;
        }
        let mut added = false;
        self.change(|panel| {
            added = u32::try_from(scan_code).is_ok_and(|code| panel.record_press(code));
        });
        added
    }

    fn record_release(self: Pin<&mut Self>, scan_code: i32) -> bool {
        if !self.rust().recording {
            return false;
        }
        let mut added = false;
        self.change(|panel| {
            added = u32::try_from(scan_code).is_ok_and(|code| panel.record_release(code));
        });
        added
    }

    /// Runs on the UI thread: where the recording stands.
    fn hear_recording(mut self: Pin<&mut Self>, recording: Recording) {
        if recording == Recording::Off {
            self.as_mut().rust_mut().record_asked = false;
        }
        self.as_mut()
            .set_record_pausing(recording == Recording::Pausing);
        self.set_recording(recording == Recording::On);
    }

    fn add_key_step(self: Pin<&mut Self>) {
        self.change(|panel| {
            panel.add_key_step();
        });
    }

    fn add_delay_step(self: Pin<&mut Self>) {
        self.change(|panel| {
            panel.add_delay_step();
        });
    }

    fn change_step(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Ok(at) = usize::try_from(at) {
                panel.change_step(at);
            }
        });
    }

    fn move_step(self: Pin<&mut Self>, at: i32, later: bool) {
        self.change(|panel| {
            if let Ok(at) = usize::try_from(at) {
                panel.move_step(at, later);
            }
        });
    }

    fn select_step(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Ok(at) = usize::try_from(at) {
                panel.select_step(at);
            }
        });
    }

    fn remove_step(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            if let Ok(at) = usize::try_from(at) {
                panel.remove_step(at);
            }
        });
    }

    fn choose_target(self: Pin<&mut Self>, at: i32) {
        self.change(|panel| {
            let id = usize::try_from(at)
                .ok()
                .and_then(|at| panel.editor.targets.get(at))
                .map(|target| target.id);
            if let Some(id) = id {
                panel.set_layer(id);
            }
        });
    }

    fn accept(mut self: Pin<&mut Self>) {
        self.as_mut().record(false);
        let panel = self.as_mut().rust_mut().panel.take();
        match panel.and_then(|p| p.outcome()) {
            Some(Outcome::Key { code, action }) => {
                hub::with(|session| session.set_key(code, action))
            }
            Some(Outcome::Chord(change)) => hub::with(|session| session.change_chord(change)),
            Some(Outcome::Sequence(change)) => {
                hub::with(|session| session.change_sequence(change));
            }
            None => {}
        }
        self.show();
    }

    fn open_chord(mut self: Pin<&mut Self>, row: i32) -> bool {
        let panel = usize::try_from(row).ok().and_then(|at| {
            self.rust()
                .view
                .as_ref()
                .and_then(|view| Panel::open_chord(view, at))
        });
        let opened = panel.is_some();
        self.as_mut().rust_mut().panel = panel;
        self.show();
        opened
    }

    fn start_chord(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().picker = Some(Picker::chord());
        self.show_pick();
    }

    fn start_sequence(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().picker = Some(Picker::sequence());
        self.show_pick();
    }

    fn open_sequence(mut self: Pin<&mut Self>, row: i32) -> bool {
        let panel = usize::try_from(row).ok().and_then(|at| {
            self.rust()
                .view
                .as_ref()
                .and_then(|view| Panel::open_sequence(view, at))
        });
        let opened = panel.is_some();
        self.as_mut().rust_mut().panel = panel;
        self.show();
        opened
    }

    fn click_key(mut self: Pin<&mut Self>, code: i32) -> bool {
        let clicked = {
            let mut this = self.as_mut().rust_mut();
            let this = &mut *this;
            match (
                this.picker.as_mut(),
                this.view.as_ref(),
                u16::try_from(code),
            ) {
                (Some(picker), Some(view), Ok(code)) => picker.click(view, code),
                _ => false,
            }
        };
        self.show_pick();
        clicked
    }

    fn pick_done(mut self: Pin<&mut Self>) -> bool {
        let panel = {
            let this = self.rust();
            this.picker
                .as_ref()
                .filter(|picker| picker.ready())
                .zip(this.view.as_ref())
                .and_then(|(picker, view)| {
                    if picker.is_sequence() {
                        Panel::new_sequence(view, picker.keys().to_vec())
                    } else {
                        Panel::new_chord(view, picker.keys().iter().copied().collect())
                    }
                })
        };
        let Some(panel) = panel else {
            return false;
        };
        self.as_mut().rust_mut().picker = None;
        self.as_mut().rust_mut().panel = Some(panel);
        self.as_mut().show_pick();
        self.show();
        true
    }

    fn cancel_pick(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().picker = None;
        self.show_pick();
    }

    /// Sets the properties of the keys being picked.
    fn show_pick(mut self: Pin<&mut Self>) {
        let (picking, ready, picked, sequence) = {
            let this = self.rust();
            match (this.picker.as_ref(), this.view.as_ref()) {
                (Some(picker), Some(view)) => (
                    true,
                    picker.ready(),
                    words(&picker.words(view)),
                    picker.is_sequence(),
                ),
                _ => (false, false, QString::default(), false),
            }
        };
        self.as_mut().set_picking_sequence(sequence);
        self.as_mut().set_picked(picked);
        self.as_mut().set_pick_ready(ready);
        self.set_picking(picking);
    }

    fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().record(false);
        self.as_mut().rust_mut().panel = None;
        self.show();
    }

    /// Changes the open panel with `change`, then shows it.
    fn change(mut self: Pin<&mut Self>, change: impl FnOnce(&mut Panel)) {
        if let Some(panel) = self.as_mut().rust_mut().panel.as_mut() {
            change(panel);
        }
        self.show();
    }

    /// Sets the properties from the panel, or closes it.
    fn show(mut self: Pin<&mut Self>) {
        let Some(panel) = self.rust().panel.clone() else {
            self.set_opened(false);
            return;
        };
        let kind = panel.choice.kind;
        let output = self
            .rust()
            .view
            .as_ref()
            .and_then(|view| panel.output(view))
            .unwrap_or(Message::NoOutputKey);
        let held = MODIFIERS
            .iter()
            .enumerate()
            .filter(|(_, m)| panel.choice.mods.contains(m))
            .fold(0, |bits, (at, _)| bits | (1 << at));
        self.as_mut().set_title(words(&panel.title()));
        self.as_mut().set_key_label(words(&panel.label));
        self.as_mut()
            .set_kanata_name(QString::from(panel.kanata_name.as_str()));
        self.as_mut()
            .set_layer_name(QString::from(panel.layer.as_str()));
        self.as_mut().set_kind_keys(
            panel
                .editor
                .kinds
                .iter()
                .map(|kind| QString::from(key(*kind)))
                .collect(),
        );
        self.as_mut().set_kind_names(
            panel
                .editor
                .kinds
                .iter()
                .map(|kind| words(&kind.message()))
                .collect(),
        );
        self.as_mut()
            .set_kind(row(panel.editor.kinds.iter().position(|k| *k == kind)));
        self.as_mut().set_wants_key(kind.wants_key());
        self.as_mut().set_wants_modifiers(kind.wants_modifiers());
        self.as_mut().set_wants_layer(panel.wants_layer());
        self.as_mut().set_resets(kind == Kind::Reset);
        self.as_mut().set_output(words(&output));
        self.as_mut().set_held(held);
        self.as_mut().set_target_names(
            panel
                .editor
                .targets
                .iter()
                .map(|target| QString::from(target.name.as_str()))
                .collect(),
        );
        self.as_mut().set_target(row(panel
            .editor
            .targets
            .iter()
            .position(|t| Some(t.id) == panel.choice.layer)));
        self.as_mut().set_reset_note(words(&panel.editor.reset));
        self.as_mut().show_tap_hold(&panel);
        self.as_mut().show_macro(&panel);
        self.as_mut().show_unicode_and_mouse(&panel);
        self.as_mut().set_can_accept(panel.action().is_some());
        self.set_opened(true);
    }

    /// Sets the properties of a Unicode action's and a mouse action's fields from `panel`.
    fn show_unicode_and_mouse(mut self: Pin<&mut Self>, panel: &Panel) {
        let kind = panel.choice.kind;
        self.as_mut().set_unicode_kind(kind == Kind::Unicode);
        self.as_mut()
            .set_unicode_text(QString::from(panel.unicode_text().as_str()));
        self.as_mut()
            .set_unicode_code(QString::from(panel.unicode_code().as_str()));
        self.as_mut()
            .set_mouse_button_kind(kind == Kind::MouseButton);
        self.as_mut().set_pointer_kind(kind.is_pointer());
        self.as_mut().set_button(row(MouseButton::ALL
            .iter()
            .position(|b| *b == panel.choice.button)));
        self.as_mut().set_direction(row(MouseDirection::ALL
            .iter()
            .position(|d| *d == panel.choice.direction)));
        self.as_mut()
            .set_mouse_interval(i32::from(panel.mouse_interval()));
        self.as_mut()
            .set_mouse_distance(i32::from(panel.mouse_distance()));
        let (interval, distance) = if kind == Kind::MouseMove {
            (Message::LabelMoveInterval, Message::LabelMoveDistance)
        } else {
            (Message::LabelWheelInterval, Message::LabelWheelDistance)
        };
        self.as_mut().set_label_mouse_interval(words(&interval));
        self.as_mut().set_label_mouse_distance(words(&distance));
    }

    /// Sets the properties of a macro's fields from `panel`.
    fn show_macro(mut self: Pin<&mut Self>, panel: &Panel) {
        let steps = self
            .rust()
            .view
            .as_ref()
            .map_or_else(Vec::new, |view| panel.steps(view));
        let kind = panel.choice.kind;
        let dance = kind == Kind::TapDance;
        self.as_mut()
            .set_macro_kind(matches!(kind, Kind::Macro | Kind::TapDance));
        self.as_mut().set_tap_dance(dance);
        self.as_mut().set_has_delays(panel.has_delays());
        self.as_mut()
            .set_dance_timeout(i32::from(panel.dance_timeout()));
        self.as_mut().set_macro_limits(words(&if dance {
            Panel::tap_dance_limits()
        } else {
            Panel::macro_limits()
        }));
        self.as_mut().set_caps_word(kind == Kind::CapsWord);
        self.as_mut().set_caps_toggle(panel.choice.caps_toggle);
        self.as_mut()
            .set_caps_timeout(i32::from(panel.caps_timeout()));
        self.as_mut()
            .set_step_count(i32::try_from(steps.len()).unwrap_or(i32::MAX));
        self.as_mut()
            .set_step_names(steps.iter().map(words).collect());
        self.as_mut().set_delay(i32::from(panel.choice.delay));
        self.as_mut().set_macro_full(panel.macro_is_full());
        self.as_mut()
            .set_can_add_key(panel.choice.key.is_some() && !panel.macro_is_full());
    }

    /// Sets the properties of a tap-hold's and a one-shot's fields from `panel`.
    fn show_tap_hold(mut self: Pin<&mut Self>, panel: &Panel) {
        self.as_mut()
            .set_tap_hold(panel.choice.kind == Kind::TapHold);
        self.as_mut()
            .set_one_shot(panel.choice.kind == Kind::OneShot);
        self.as_mut()
            .set_one_shot_timeout(i32::from(panel.one_shot_timeout()));
        self.as_mut().set_variant(row(TapHoldVariant::ALL
            .iter()
            .position(|v| *v == panel.choice.variant)));
        self.as_mut().set_hold_names(
            panel
                .editor
                .holds
                .iter()
                .map(|hold| words(&hold.message()))
                .collect(),
        );
        self.as_mut().set_hold(row(panel
            .editor
            .holds
            .iter()
            .position(|h| *h == panel.choice.hold)));
        self.as_mut()
            .set_wants_hold_modifier(panel.choice.hold == HoldChoice::Modifier);
        self.as_mut().set_hold_modifier(row(MODIFIERS
            .iter()
            .position(|m| *m == panel.choice.hold_modifier)));
        self.as_mut()
            .set_tap_timeout(i32::from(panel.tap_timeout()));
        self.as_mut()
            .set_hold_timeout(i32::from(panel.hold_timeout()));
        self.as_mut()
            .set_prior_idle(i32::from(panel.choice.prior_idle.unwrap_or(0)));
        self.as_mut().set_own_timings(panel.has_own_timings());
    }

    /// Runs on the UI thread: the view the session sent. An open panel follows it, or closes when its key or layer is
    /// no longer shown.
    fn hear(mut self: Pin<&mut Self>, view: KeyboardView) {
        let open = self.rust().panel.is_some();
        {
            let mut this = self.as_mut().rust_mut();
            let this = &mut *this;
            if let Some(panel) = this.panel.as_mut()
                && !panel.follow(&view)
            {
                this.panel = None;
            }
            this.view = Some(view);
        }
        if open {
            self.as_mut().show();
        }
        if self.rust().picker.is_some() {
            self.show_pick();
        }
    }
}

impl cxx_qt::Initialize for ffi::KeyEditor {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        hub::listen(move |event| match event {
            Event::Keyboard(view) => {
                let view = (**view).clone();
                // a failed queue means the object is gone, and with it the page: the hub drops this listener
                object.queue(move |object| object.hear(view)).is_ok()
            }
            Event::Recording(recording) => {
                let recording = *recording;
                object
                    .queue(move |object| object.hear_recording(recording))
                    .is_ok()
            }
            _ => true,
        });
    }
}
