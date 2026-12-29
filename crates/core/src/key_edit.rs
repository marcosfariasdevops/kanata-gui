//! The key edit panel (#19): what the user can make a key of the shown layer do, and the action a choice gives.
//!
//! A frontend opens a [`Panel`] on a key of the [`KeyboardView`] (the key the user clicked or focused and activated), lets
//! the user change its [`Choice`] through the panel's methods, and after each sends what [`Panel::take_change`] gives to the
//! session as the key's new action on the shown layer (#278): a complete choice counts at once, and an incomplete one leaves
//! the key as it was ([`Panel::missing`]). The output key is picked from every key kanata names, by category or by a search
//! ([`crate::key_picker`]). The panel offers the actions of #10: another key, a key with modifiers, nothing
//! (`XX`), a layer while held (`layer-while-held`), a switch to a layer (`layer-switch`) and the reset to the default
//! (the key itself on the base layer, transparent `_` on another), and a tap-hold (#33): a key when tapped, a modifier or
//! a layer while held, of one of the [`TapHoldVariant`]s, with the preset's timings or its own, and a one-shot (#34): the next
//! key press gets a modifier or lands on a layer, within the preset's timeout or the key's own. A layer action points at
//! another layer of the preset, so it is offered only where the preset has one.
//! A Unicode character (#41) is typed in as the character or its `U+` code, and a mouse action (#42) is a button, or a
//! direction of the wheel or the pointer with an interval and a distance, the preset's or the key's own.
//! A macro (#35) is a list of steps the user builds: the output key (with the modifiers held) or a delay is added as a
//! step, and a step is moved, changed or removed by its place in the list; the limits are the preset module's. A
//! tap-dance (#71) is built the same way, from keys only and a list of its own, one step for each count of taps; a
//! caps-word (#71) is a timeout and whether pressing it again ends it. A tap-hold (#68) can be one of the opposite-hand
//! variants, and wait for typing to pause (`prior_idle`).
//! The same panel sets a chord's action (#43): it opens on a chord of the list, or on the keys of a new one, offers every
//! layer as a target and no reset, and its [`Panel::outcome`] is the change for the session to make.

use crate::chords::{ChordChange, SequenceChange};
use crate::key_picker::{self, Category, Found, KeyChoice};
use crate::keyboard::{KeyboardView, chord, modifier_cap};
use crate::keys;
use crate::preset::{
    Action, CAPS_WORD_TIMEOUT, Hold, LayerId, MACRO_MAX_DELAY_MS, MACRO_MAX_STEPS,
    MOUSE_MAX_DISTANCE, MacroStep, Modifier, MouseButton, MouseDirection, MouseTimings,
    TAP_DANCE_MAX_STEPS, TAP_DANCE_MIN_STEPS, TAP_DANCE_TIMEOUT, TapHoldTimings, TapHoldVariant,
    dance_fits, macro_fits, parse_codepoint, unicode_char,
};
use crate::text::Message;
use std::collections::{BTreeSet, VecDeque};

/// The modifiers a key can hold, in the order the panel lists them.
pub const MODIFIERS: [Modifier; 8] = [
    Modifier::LeftCtrl,
    Modifier::RightCtrl,
    Modifier::LeftShift,
    Modifier::RightShift,
    Modifier::LeftAlt,
    Modifier::RightAlt,
    Modifier::LeftMeta,
    Modifier::RightMeta,
];

/// The sections the panel lists the kinds of action in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Sends keys.
    Keys,
    /// Gives the key more than one use.
    MoreUses,
    /// Changes the layer.
    Layers,
    /// The mouse's buttons, wheel and pointer.
    Mouse,
    /// Turns the key off.
    Off,
}

impl Section {
    /// What the panel calls the section.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::Keys => Message::SectionKeys,
            Self::MoreUses => Message::SectionMoreUses,
            Self::Layers => Message::SectionLayers,
            Self::Mouse => Message::SectionMouse,
            Self::Off => Message::SectionOff,
        }
    }
}

/// The kinds of action the panel offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another key.
    Key,
    /// Another key with modifiers held.
    KeyWithMods,
    /// One key when tapped, a modifier or a layer when held.
    TapHold,
    /// A list of keys and delays, each tapped in turn.
    Macro,
    /// The next key press gets a modifier, or lands on a layer.
    OneShot,
    /// A different key for each count of taps in a row.
    TapDance,
    /// Capitals for the word typed next.
    CapsWord,
    /// The leader key: the keys typed next are matched against the leader sequences (#70).
    Leader,
    /// One Unicode character.
    Unicode,
    /// A mouse button, held while the key is.
    MouseButton,
    /// The mouse wheel, scrolling while the key is held.
    MouseWheel,
    /// The pointer, moving while the key is held.
    MouseMove,
    /// Nothing (`XX`).
    Disable,
    /// Another layer while the key is held.
    LayerWhileHeld,
    /// Another layer until the next switch.
    LayerSwitch,
    /// What the key does by default: itself on the base layer, the base layer's action on another.
    Reset,
}

impl Kind {
    /// What the panel calls the kind.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::Key => Message::KindKey,
            Self::KeyWithMods => Message::KindKeyWithMods,
            Self::TapHold => Message::KindTapHold,
            Self::Macro => Message::KindMacro,
            Self::OneShot => Message::KindOneShot,
            Self::TapDance => Message::KindTapDance,
            Self::CapsWord => Message::KindCapsWord,
            Self::Leader => Message::KindLeader,
            Self::Unicode => Message::KindUnicode,
            Self::MouseButton => Message::KindMouseButton,
            Self::MouseWheel => Message::KindMouseWheel,
            Self::MouseMove => Message::KindMouseMove,
            Self::Disable => Message::KindDisable,
            Self::LayerWhileHeld => Message::KindLayerWhileHeld,
            Self::LayerSwitch => Message::KindLayerSwitch,
            Self::Reset => Message::KindReset,
        }
    }

    /// The section the kind is listed in; none for the default, which comes before them.
    #[must_use]
    pub const fn section(self) -> Option<Section> {
        Some(match self {
            Self::Key | Self::KeyWithMods | Self::Macro | Self::Unicode => Section::Keys,
            Self::TapHold | Self::TapDance | Self::OneShot | Self::CapsWord | Self::Leader => {
                Section::MoreUses
            }
            Self::LayerWhileHeld | Self::LayerSwitch => Section::Layers,
            Self::MouseButton | Self::MouseWheel | Self::MouseMove => Section::Mouse,
            Self::Disable => Section::Off,
            Self::Reset => return None,
        })
    }

    /// The kind needs an output key.
    #[must_use]
    pub const fn wants_key(self) -> bool {
        matches!(
            self,
            Self::Key | Self::KeyWithMods | Self::TapHold | Self::Macro | Self::TapDance
        )
    }

    /// The kind scrolls the wheel or moves the pointer: a direction, an interval and a distance.
    #[must_use]
    pub const fn is_pointer(self) -> bool {
        matches!(self, Self::MouseWheel | Self::MouseMove)
    }

    /// The kind takes modifiers held with the output key.
    #[must_use]
    pub const fn wants_modifiers(self) -> bool {
        matches!(self, Self::KeyWithMods | Self::Macro | Self::TapDance)
    }

    /// The kind needs a layer, whatever else it is given (a tap-hold's is its hold's: [`Panel::wants_layer`]).
    #[must_use]
    pub const fn wants_layer(self) -> bool {
        matches!(self, Self::LayerWhileHeld | Self::LayerSwitch)
    }
}

/// The delay a new delay step starts with, in ms.
const DEFAULT_DELAY_MS: u16 = 100;

/// What a tap-hold does while held, as the panel offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldChoice {
    /// A modifier.
    Modifier,
    /// A layer, active while the key is held.
    Layer,
}

impl HoldChoice {
    /// What the panel calls the choice.
    #[must_use]
    pub const fn message(self) -> Message {
        match self {
            Self::Modifier => Message::HoldModifier,
            Self::Layer => Message::HoldLayer,
        }
    }
}

/// What the panel calls a tap-hold variant.
#[must_use]
pub const fn variant_message(variant: TapHoldVariant) -> Message {
    match variant {
        TapHoldVariant::TapHold => Message::VariantTapHold,
        TapHoldVariant::TapHoldPress => Message::VariantTapHoldPress,
        TapHoldVariant::TapHoldRelease => Message::VariantTapHoldRelease,
        TapHoldVariant::TapHoldOppositeHand => Message::VariantTapHoldOppositeHand,
        TapHoldVariant::TapHoldOppositeHandRelease => Message::VariantTapHoldOppositeHandRelease,
    }
}

/// What the panel calls a mouse button.
#[must_use]
pub const fn button_message(button: MouseButton) -> Message {
    match button {
        MouseButton::Left => Message::MouseButtonLeft,
        MouseButton::Right => Message::MouseButtonRight,
        MouseButton::Middle => Message::MouseButtonMiddle,
        MouseButton::Forward => Message::MouseButtonForward,
        MouseButton::Back => Message::MouseButtonBack,
    }
}

/// What the panel calls a direction of the wheel or the pointer.
#[must_use]
pub const fn direction_message(direction: MouseDirection) -> Message {
    match direction {
        MouseDirection::Up => Message::DirectionUp,
        MouseDirection::Down => Message::DirectionDown,
        MouseDirection::Left => Message::DirectionLeft,
        MouseDirection::Right => Message::DirectionRight,
    }
}

/// A layer a layer action can point at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub id: LayerId,
    /// The user's own name, shown as it is.
    pub name: String,
}

/// What the panel offers on the shown layer of an app preset, the same for each of its keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    /// The kinds of action offered, in order, those of one [`Section`] together: the layer actions only where there is
    /// another layer to point at.
    pub kinds: Vec<Kind>,
    /// The layers a layer action can point at: every layer but the shown one, in the preset's order.
    pub targets: Vec<Target>,
    /// What the reset to the default does on the shown layer.
    pub reset: Message,
    /// What a tap-hold can hold: a modifier, and a layer where there is one to point at.
    pub holds: Vec<HoldChoice>,
    /// The preset's tap-hold timings, which a key without its own takes.
    pub timings: TapHoldTimings,
    /// The preset's one-shot timeout, which a key without its own takes.
    pub one_shot_timeout: u16,
    /// The preset's wheel and pointer values, which a key without its own takes (#42).
    pub mouse: MouseTimings,
    /// The keys the output key is picked from, in the panel's order (#278).
    pub keys: Vec<KeyChoice>,
}

impl Editor {
    /// The editor of the shown layer, `base` when it is the base layer, with the other layers as targets.
    #[must_use]
    pub fn new(
        base: bool,
        targets: Vec<Target>,
        timings: TapHoldTimings,
        one_shot_timeout: u16,
    ) -> Self {
        let kinds = [
            Kind::Reset,
            Kind::Key,
            Kind::KeyWithMods,
            Kind::Macro,
            Kind::Unicode,
            Kind::TapHold,
            Kind::TapDance,
            Kind::OneShot,
            Kind::CapsWord,
            Kind::Leader,
            Kind::LayerWhileHeld,
            Kind::LayerSwitch,
            Kind::MouseButton,
            Kind::MouseWheel,
            Kind::MouseMove,
            Kind::Disable,
        ]
        .into_iter()
        .filter(|kind| !kind.wants_layer() || !targets.is_empty())
        .collect();
        let holds = if targets.is_empty() {
            vec![HoldChoice::Modifier]
        } else {
            vec![HoldChoice::Modifier, HoldChoice::Layer]
        };
        Self {
            kinds,
            targets,
            reset: if base {
                Message::ResetBase
            } else {
                Message::ResetLayer
            },
            holds,
            timings,
            one_shot_timeout,
            mouse: MouseTimings::default(),
            keys: Vec::new(),
        }
    }

    /// The editor with the preset's wheel and pointer values, which the panel shows for a key that has none of its own.
    #[must_use]
    pub fn with_mouse(mut self, mouse: MouseTimings) -> Self {
        self.mouse = mouse;
        self
    }

    /// The editor with the keys the output key is picked from.
    #[must_use]
    pub fn with_keys(mut self, keys: Vec<KeyChoice>) -> Self {
        self.keys = keys;
        self
    }

    /// What `kind` does, in a line under its name; none for one whose name says it.
    #[must_use]
    pub fn explanation(&self, kind: Kind) -> Option<Message> {
        Some(match kind {
            Kind::Key => Message::ExplainKey,
            Kind::KeyWithMods => Message::ExplainKeyWithMods,
            Kind::Macro => Message::ExplainMacro,
            Kind::Unicode => Message::ExplainUnicode,
            Kind::TapHold => Message::ExplainTapHold,
            Kind::TapDance => Message::ExplainTapDance,
            Kind::OneShot => Message::ExplainOneShot,
            Kind::CapsWord => Message::ExplainCapsWord,
            Kind::LayerWhileHeld => Message::ExplainLayerWhileHeld,
            Kind::LayerSwitch => Message::ExplainLayerSwitch,
            Kind::Disable => Message::ExplainDisable,
            Kind::Reset => self.reset.clone(),
            Kind::Leader | Kind::MouseButton | Kind::MouseWheel | Kind::MouseMove => return None,
        })
    }

    /// The name in full of the key with evdev `code`, else kanata's name of it, else its code.
    fn key_name(&self, code: u16) -> Message {
        self.keys.iter().find(|key| key.code == code).map_or_else(
            || Message::KeyText {
                text: keys::kanata_name(code).map_or_else(|| code.to_string(), str::to_owned),
            },
            |key| key.name.clone(),
        )
    }
}

/// What the user chose for a key: the kind and what it needs. The values of the other kinds stay, so switching kinds
/// back and forth loses nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub kind: Kind,
    /// The output key, by evdev code.
    pub key: Option<u16>,
    pub mods: BTreeSet<Modifier>,
    /// The layer of a layer action, or of a tap-hold that holds a layer.
    pub layer: Option<LayerId>,
    /// A tap-hold's variant; its tap key is `key`.
    pub variant: TapHoldVariant,
    /// What a tap-hold holds: the modifier `hold_modifier`, or the layer `layer`.
    pub hold: HoldChoice,
    pub hold_modifier: Modifier,
    /// A tap-hold's own timings; `None` is the preset's.
    pub tap_timeout: Option<u16>,
    pub hold_timeout: Option<u16>,
    /// A macro's steps.
    pub steps: Vec<MacroStep>,
    /// The delay the next delay step gets, in ms.
    pub delay: u16,
    /// A one-shot's own timeout; `None` is the preset's. What it applies is `hold`, `hold_modifier` and `layer`.
    pub one_shot_timeout: Option<u16>,
    /// A tap-hold's prior-idle time (#68); `None` writes none.
    pub prior_idle: Option<u16>,
    /// A tap-dance's steps, one for each count of taps (#71); the list of a macro is `steps`.
    pub dance: Vec<MacroStep>,
    /// A tap-dance's own timeout; `None` is [`TAP_DANCE_TIMEOUT`].
    pub dance_timeout: Option<u16>,
    /// Whether pressing a caps-word again ends it (#71).
    pub caps_toggle: bool,
    /// A caps-word's own timeout; `None` is [`CAPS_WORD_TIMEOUT`].
    pub caps_timeout: Option<u16>,
    /// A Unicode action's character, by codepoint; `None` before one is typed in, or when what was typed is none.
    pub codepoint: Option<u32>,
    /// The mouse button of a button action.
    pub button: MouseButton,
    /// The direction of a wheel or a pointer action.
    pub direction: MouseDirection,
    /// A wheel action's own interval and distance; `None` is the preset's.
    pub wheel_interval: Option<u16>,
    pub wheel_distance: Option<u16>,
    /// A pointer action's own interval and distance; `None` is the preset's.
    pub move_interval: Option<u16>,
    pub move_distance: Option<u16>,
}

impl Choice {
    /// The choice of a key that does what it does by default, with the values of every kind at their start.
    fn blank() -> Self {
        Self {
            kind: Kind::Reset,
            key: None,
            mods: BTreeSet::new(),
            layer: None,
            variant: TapHoldVariant::TapHold,
            hold: HoldChoice::Modifier,
            hold_modifier: Modifier::LeftCtrl,
            tap_timeout: None,
            hold_timeout: None,
            steps: Vec::new(),
            delay: DEFAULT_DELAY_MS,
            one_shot_timeout: None,
            prior_idle: None,
            dance: Vec::new(),
            dance_timeout: None,
            caps_toggle: false,
            caps_timeout: None,
            codepoint: None,
            button: MouseButton::Left,
            direction: MouseDirection::Up,
            wheel_interval: None,
            wheel_distance: None,
            move_interval: None,
            move_distance: None,
        }
    }

    /// The choice that gives `action`.
    #[must_use]
    pub fn of(action: &Action) -> Self {
        let mut choice = Self::blank();
        match action {
            Action::Passthrough => {}
            Action::Key { code } => {
                choice.kind = Kind::Key;
                choice.key = Some(*code);
            }
            Action::KeyWithMods { mods, code } => {
                choice.kind = Kind::KeyWithMods;
                choice.key = Some(*code);
                choice.mods.clone_from(mods);
            }
            Action::NoOp => choice.kind = Kind::Disable,
            Action::Leader => choice.kind = Kind::Leader,
            Action::LayerWhileHeld { layer } => {
                choice.kind = Kind::LayerWhileHeld;
                choice.layer = Some(*layer);
            }
            Action::LayerSwitch { layer } => {
                choice.kind = Kind::LayerSwitch;
                choice.layer = Some(*layer);
            }
            Action::Macro { steps } => {
                choice.kind = Kind::Macro;
                choice.steps.clone_from(steps);
            }
            Action::TapHold {
                variant,
                tap,
                hold,
                tap_timeout,
                hold_timeout,
                prior_idle,
            } => {
                choice.kind = Kind::TapHold;
                choice.variant = *variant;
                choice.prior_idle = *prior_idle;
                choice.key = Some(*tap);
                choice.tap_timeout = *tap_timeout;
                choice.hold_timeout = *hold_timeout;
                match hold {
                    Hold::Modifier { modifier } => {
                        choice.hold = HoldChoice::Modifier;
                        choice.hold_modifier = *modifier;
                    }
                    Hold::Layer { layer } => {
                        choice.hold = HoldChoice::Layer;
                        choice.layer = Some(*layer);
                    }
                }
            }
            Action::TapDance { steps, timeout } => {
                choice.kind = Kind::TapDance;
                choice.dance.clone_from(steps);
                choice.dance_timeout = *timeout;
            }
            Action::CapsWord { toggle, timeout } => {
                choice.kind = Kind::CapsWord;
                choice.caps_toggle = *toggle;
                choice.caps_timeout = *timeout;
            }
            Action::Unicode { .. }
            | Action::MouseButton { .. }
            | Action::MouseWheel { .. }
            | Action::MouseMove { .. } => choice.of_unicode_or_mouse(action),
            Action::OneShot { effect, timeout } => {
                choice.kind = Kind::OneShot;
                choice.one_shot_timeout = *timeout;
                match effect {
                    Hold::Modifier { modifier } => {
                        choice.hold = HoldChoice::Modifier;
                        choice.hold_modifier = *modifier;
                    }
                    Hold::Layer { layer } => {
                        choice.hold = HoldChoice::Layer;
                        choice.layer = Some(*layer);
                    }
                }
            }
        }
        choice
    }

    /// Sets the choice to the Unicode or mouse `action`; any other is left as it is.
    fn of_unicode_or_mouse(&mut self, action: &Action) {
        let choice = self;
        match action {
            Action::Unicode { codepoint } => {
                choice.kind = Kind::Unicode;
                choice.codepoint = Some(*codepoint);
            }
            Action::MouseButton { button } => {
                choice.kind = Kind::MouseButton;
                choice.button = *button;
            }
            Action::MouseWheel {
                direction,
                interval,
                distance,
            } => {
                choice.kind = Kind::MouseWheel;
                choice.direction = *direction;
                choice.wheel_interval = *interval;
                choice.wheel_distance = *distance;
            }
            Action::MouseMove {
                direction,
                interval,
                distance,
            } => {
                choice.kind = Kind::MouseMove;
                choice.direction = *direction;
                choice.move_interval = *interval;
                choice.move_distance = *distance;
            }
            _ => {}
        }
    }

    /// What a tap-hold holds or a one-shot applies; `None` for a layer that is not chosen.
    fn held(&self) -> Option<Hold> {
        Some(match self.hold {
            HoldChoice::Modifier => Hold::Modifier {
                modifier: self.hold_modifier,
            },
            HoldChoice::Layer => Hold::Layer { layer: self.layer? },
        })
    }

    /// The action the choice gives; `None` while it misses what its kind needs: an output key kanata names, a
    /// modifier for a key with modifiers, a layer.
    #[must_use]
    pub fn action(&self) -> Option<Action> {
        let key = self.key.filter(|code| keys::kanata_name(*code).is_some());
        Some(match self.kind {
            Kind::Key => Action::Key { code: key? },
            Kind::KeyWithMods if !self.mods.is_empty() => Action::KeyWithMods {
                mods: self.mods.clone(),
                code: key?,
            },
            Kind::KeyWithMods => return None,
            Kind::TapHold => Action::TapHold {
                variant: self.variant,
                tap: key?,
                hold: self.held()?,
                tap_timeout: self.tap_timeout,
                hold_timeout: self.hold_timeout,
                prior_idle: self.prior_idle,
            },
            Kind::Macro => macro_fits(&self.steps).then(|| Action::Macro {
                steps: self.steps.clone(),
            })?,
            Kind::OneShot => Action::OneShot {
                effect: self.held()?,
                timeout: self.one_shot_timeout,
            },
            Kind::TapDance => dance_fits(&self.dance).then(|| Action::TapDance {
                steps: self.dance.clone(),
                timeout: self.dance_timeout,
            })?,
            Kind::CapsWord => Action::CapsWord {
                toggle: self.caps_toggle,
                timeout: self.caps_timeout,
            },
            Kind::Unicode => Action::Unicode {
                codepoint: self.codepoint.filter(|c| unicode_char(*c).is_some())?,
            },
            Kind::MouseButton => Action::MouseButton {
                button: self.button,
            },
            Kind::MouseWheel => Action::MouseWheel {
                direction: self.direction,
                interval: self.wheel_interval,
                distance: self.wheel_distance,
            },
            Kind::MouseMove => Action::MouseMove {
                direction: self.direction,
                interval: self.move_interval,
                distance: self.move_distance,
            },
            Kind::Disable => Action::NoOp,
            Kind::Leader => Action::Leader,
            Kind::LayerWhileHeld => Action::LayerWhileHeld { layer: self.layer? },
            Kind::LayerSwitch => Action::LayerSwitch { layer: self.layer? },
            Kind::Reset => Action::Passthrough,
        })
    }
}

/// What the panel changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A key of the shown layer.
    Key,
    /// The chord at this place of the list, which has these keys (#43).
    Chord(usize, BTreeSet<u16>),
    /// A new chord of these keys.
    NewChord(BTreeSet<u16>),
    /// The leader sequence at this place of the list, which has these keys (#70).
    Sequence(usize, Vec<u16>),
    /// A new leader sequence of these keys, in order.
    NewSequence(Vec<u16>),
}

/// The change an accepted panel makes, for the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// What the key with evdev `code` does on the shown layer.
    Key { code: u16, action: Action },
    /// A change to the chords.
    Chord(ChordChange),
    /// A change to the leader sequences.
    Sequence(SequenceChange),
}

/// The panel open on one key of the shown layer, or on a chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    /// The key changed, by evdev code.
    pub code: u16,
    /// Its name in full.
    pub label: Message,
    /// kanata's name of the key, as a config names it.
    pub kanata_name: String,
    /// The name of the shown layer, which the change goes to.
    pub layer: String,
    pub editor: Editor,
    pub choice: Choice,
    /// The category of keys shown, while nothing is searched for.
    pub category: Category,
    /// What is searched for among the keys.
    pub search: String,
    /// The key's action as the view showed it last.
    shown: Action,
    /// The actions given to the session that no view has shown yet, the oldest first.
    sent: VecDeque<Action>,
    pub subject: Subject,
    /// The modifiers held while a macro is recorded (#69).
    pub recorder: Recorder,
}

/// What a recording of a macro (#69) remembers between key events: the modifiers held, and a modifier pressed with no
/// other key since, which is a step of its own when released.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recorder {
    held: BTreeSet<Modifier>,
    lone: Option<u16>,
}

/// The modifier a key with this evdev code is, if it is one.
const fn modifier_of(code: u16) -> Option<Modifier> {
    Some(match code {
        29 => Modifier::LeftCtrl,
        97 => Modifier::RightCtrl,
        42 => Modifier::LeftShift,
        54 => Modifier::RightShift,
        56 => Modifier::LeftAlt,
        100 => Modifier::RightAlt,
        125 => Modifier::LeftMeta,
        126 => Modifier::RightMeta,
        _ => return None,
    })
}

/// The evdev code of an XKB keycode, which is the evdev code plus 8.
fn evdev(xkb_keycode: u32) -> Option<u16> {
    xkb_keycode
        .checked_sub(8)
        .and_then(|code| u16::try_from(code).ok())
}

impl Panel {
    /// The panel on the key with evdev `code` of `view`, its choice the key's action on the shown layer. `None` for a key
    /// the view does not have, or a view without an app preset, whose keys cannot be changed.
    #[must_use]
    pub fn open(view: &KeyboardView, code: u16) -> Option<Self> {
        let editor = view.editor.clone()?;
        let key = view.keys.iter().find(|key| key.code == code)?;
        let choice = key.choice.clone();
        Some(Self {
            code,
            label: editor.key_name(code),
            kanata_name: key.kanata_name.clone(),
            layer: view.layer.clone().unwrap_or_default(),
            category: choice
                .key
                .and_then(|code| editor.keys.iter().find(|key| key.code == code))
                .map_or(Category::Typing, |key| key.category),
            search: String::new(),
            editor,
            shown: choice.action().unwrap_or(Action::Passthrough),
            sent: VecDeque::new(),
            choice,
            subject: Subject::Key,
            recorder: Recorder::default(),
        })
    }

    /// The panel on the chord at `at` of the view's list (#43), its choice the chord's action. `None` for a chord the
    /// view does not have.
    #[must_use]
    pub fn open_chord(view: &KeyboardView, at: usize) -> Option<Self> {
        let chord = view.chords.get(at)?;
        Some(Self {
            choice: Choice::of(&chord.chord.action),
            subject: Subject::Chord(at, chord.chord.keys.clone()),
            ..Self::chord_panel(view, &chord.chord.keys)?
        })
    }

    /// The panel on a new chord of `keys` (#43), its choice a key to pick. `None` for a view without an app preset.
    #[must_use]
    pub fn new_chord(view: &KeyboardView, codes: &BTreeSet<u16>) -> Option<Self> {
        let mut panel = Self::chord_panel(view, codes)?;
        panel.set_kind(Kind::Key);
        Some(panel)
    }

    /// The panel on the leader sequence at `at` of the view's list (#70), its choice the sequence's action. `None` for a
    /// sequence the view does not have.
    #[must_use]
    pub fn open_sequence(view: &KeyboardView, at: usize) -> Option<Self> {
        let sequence = view.sequences.get(at)?;
        Some(Self {
            choice: Choice::of(&sequence.sequence.action),
            subject: Subject::Sequence(at, sequence.sequence.keys.clone()),
            ..Self::sequence_panel(view, &sequence.sequence.keys)?
        })
    }

    /// The panel on a new leader sequence of `codes`, in order (#70), its choice a key to pick. `None` for a view
    /// without an app preset.
    #[must_use]
    pub fn new_sequence(view: &KeyboardView, codes: &[u16]) -> Option<Self> {
        let mut panel = Self::sequence_panel(view, codes)?;
        panel.set_kind(Kind::Key);
        Some(panel)
    }

    /// A panel on the sequence of `codes`: a chord's, but a sequence's keys in order, and no leader action.
    fn sequence_panel(view: &KeyboardView, codes: &[u16]) -> Option<Self> {
        let mut panel = Self::chord_panel(view, &BTreeSet::new())?;
        let names: Vec<&str> = codes
            .iter()
            .filter_map(|code| keys::kanata_name(*code))
            .collect();
        panel.label = crate::chords::in_order(view, codes.iter().copied());
        panel.kanata_name = names.join(" ");
        panel.editor.kinds.retain(|kind| *kind != Kind::Leader);
        panel.subject = Subject::NewSequence(codes.to_vec());
        Some(panel)
    }

    /// A panel on the chord of `codes`, with no choice yet.
    fn chord_panel(view: &KeyboardView, codes: &BTreeSet<u16>) -> Option<Self> {
        let names: Vec<&str> = codes
            .iter()
            .filter_map(|code| keys::kanata_name(*code))
            .collect();
        Some(Self {
            code: 0,
            category: Category::Typing,
            search: String::new(),
            shown: Action::Passthrough,
            sent: VecDeque::new(),
            label: crate::chords::together(view, codes.iter().copied()),
            kanata_name: names.join(" "),
            layer: String::new(),
            editor: view.chord_editor.clone()?,
            choice: Choice::of(&Action::Passthrough),
            subject: Subject::NewChord(codes.clone()),
            recorder: Recorder::default(),
        })
    }

    /// The panel keeps its choice on a new view of the same key or chord: the labels and the targets are the new view's.
    /// `false` when the new view no longer has the key, the layer or the chord, and the panel is to close.
    pub fn follow(&mut self, view: &KeyboardView) -> bool {
        let fresh = match &self.subject {
            Subject::Key => Self::open(view, self.code).filter(|fresh| fresh.layer == self.layer),
            // the chord at the same place, with the same keys: after a removal another chord may be there
            Subject::Chord(at, _) => {
                Self::open_chord(view, *at).filter(|fresh| fresh.subject == self.subject)
            }
            Subject::NewChord(codes) => Self::new_chord(view, codes),
            Subject::Sequence(at, _) => {
                Self::open_sequence(view, *at).filter(|fresh| fresh.subject == self.subject)
            }
            Subject::NewSequence(codes) => Self::new_sequence(view, codes),
        };
        let Some(mut fresh) = fresh else {
            return false;
        };
        if fresh.layer != self.layer {
            return false;
        }
        fresh.search = std::mem::take(&mut self.search);
        fresh.category = self.category;
        fresh.sent = std::mem::take(&mut self.sent);
        // a view may show an older change of this panel's while a newer one is on its way, and skip some
        let own = fresh.sent.iter().position(|sent| *sent == fresh.shown);
        if let Some(at) = own {
            fresh.sent.drain(..=at);
        } else if fresh.shown != self.shown {
            fresh.sent.clear();
            *self = fresh;
            return true;
        }
        fresh.choice = self.choice.clone();
        fresh.recorder = self.recorder.clone();
        if fresh.editor.kinds.contains(&fresh.choice.kind) {
            // a layer kind whose layer is gone points at the first target again
            fresh.set_kind(fresh.choice.kind);
        } else if fresh.editor.kinds.contains(&Kind::Reset) {
            fresh.choice.kind = Kind::Reset;
        } else {
            fresh.choice.kind = Kind::Key;
        }
        *self = fresh;
        true
    }

    /// The change the panel makes when accepted; `None` while the choice is not complete.
    #[must_use]
    pub fn outcome(&self) -> Option<Outcome> {
        let action = self.action()?;
        Some(match &self.subject {
            Subject::Key => Outcome::Key {
                code: self.code,
                action,
            },
            Subject::Chord(at, _) => Outcome::Chord(ChordChange::Action { at: *at, action }),
            Subject::NewChord(keys) => Outcome::Chord(ChordChange::Add {
                keys: keys.clone(),
                action,
            }),
            Subject::Sequence(at, _) => {
                Outcome::Sequence(SequenceChange::Action { at: *at, action })
            }
            Subject::NewSequence(keys) => Outcome::Sequence(SequenceChange::Add {
                keys: keys.clone(),
                action,
            }),
        })
    }

    /// The panel's title: it changes a key or a chord.
    #[must_use]
    pub fn title(&self, key: String) -> Message {
        match self.subject {
            Subject::Key => Message::KeyEditTitleOf { key },
            Subject::Chord(..) | Subject::NewChord(_) => Message::ChordEditTitle,
            Subject::Sequence(..) | Subject::NewSequence(_) => Message::SequenceEditTitle,
        }
    }

    /// The key and its new action, to send to the session, where the choice is complete and not what the key does or was
    /// told to do already. The panel counts it as sent.
    #[must_use]
    pub fn take_change(&mut self) -> Option<(u16, Action)> {
        let action = self.action()?;
        if !matches!(self.subject, Subject::Key) {
            return None;
        }
        if *self.sent.back().unwrap_or(&self.shown) == action {
            return None;
        }
        self.sent.push_back(action.clone());
        Some((self.code, action))
    }

    /// What the choice misses before it changes the key; none for a complete one.
    #[must_use]
    pub fn missing(&self) -> Option<Message> {
        if self.action().is_some() {
            return None;
        }
        Some(match self.choice.kind {
            Kind::KeyWithMods if self.choice.key.is_some() => Message::MissingModifier,
            Kind::Macro => Message::MissingStep,
            Kind::TapDance => Message::MissingTaps,
            Kind::Unicode => Message::MissingCharacter,
            _ => Message::MissingKey,
        })
    }

    /// Whether the panel shows the keys to pick from: the kind needs an output key, or the key does what it does by
    /// default, and picking one remaps it.
    #[must_use]
    pub const fn picks_key(&self) -> bool {
        self.choice.kind.wants_key() || matches!(self.choice.kind, Kind::Reset)
    }

    /// The keys to pick from: those the search finds, or the shown category's while nothing is searched for.
    #[must_use]
    pub fn choices(&self) -> Vec<Found> {
        if self.searches() {
            return key_picker::search(&self.editor.keys, &self.search);
        }
        self.editor
            .keys
            .iter()
            .filter(|key| key.category == self.category)
            .map(|key| Found {
                key: key.clone(),
                note: key.category.message(),
            })
            .collect()
    }

    /// Whether something is searched for among the keys.
    #[must_use]
    pub fn searches(&self) -> bool {
        !self.search.trim().is_empty()
    }

    /// Show the keys of `category`, and no search.
    pub fn set_category(&mut self, category: Category) {
        self.category = category;
        self.search.clear();
    }

    /// Search the keys for `text`; an empty one shows the category again.
    pub fn set_search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
    }

    /// Give the key its default action again.
    pub fn reset(&mut self) {
        self.set_kind(Kind::Reset);
    }

    /// Whether the choice points at a layer: a layer kind, or a tap-hold that holds one.
    #[must_use]
    pub fn wants_layer(&self) -> bool {
        self.choice.kind.wants_layer()
            || (matches!(self.choice.kind, Kind::TapHold | Kind::OneShot)
                && self.choice.hold == HoldChoice::Layer)
    }

    /// Choose the kind `kind`, if offered. A layer kind with no layer chosen yet points at the first target.
    pub fn set_kind(&mut self, kind: Kind) {
        if !self.editor.kinds.contains(&kind) {
            return;
        }
        self.choice.kind = kind;
        self.settle();
    }

    /// Keeps the choice to what the editor offers: no layer hold without a layer to point at, and a layer that is
    /// a target, the first one when it is not.
    fn settle(&mut self) {
        if !self.editor.holds.contains(&self.choice.hold) {
            self.choice.hold = HoldChoice::Modifier;
        }
        let chosen = self
            .choice
            .layer
            .is_some_and(|id| self.editor.targets.iter().any(|t| t.id == id));
        if self.wants_layer() && !chosen {
            self.choice.layer = self.editor.targets.first().map(|t| t.id);
        }
    }

    /// Choose a tap-hold's variant.
    pub fn set_variant(&mut self, variant: TapHoldVariant) {
        self.choice.variant = variant;
    }

    /// Choose what a tap-hold holds, if offered.
    pub fn set_hold(&mut self, hold: HoldChoice) {
        if self.editor.holds.contains(&hold) {
            self.choice.hold = hold;
            self.settle();
        }
    }

    /// Choose the modifier a tap-hold holds.
    pub fn set_hold_modifier(&mut self, modifier: Modifier) {
        self.choice.hold_modifier = modifier;
    }

    /// Give the tap-hold its own tap repeat timeout, `None` for the preset's.
    pub fn set_tap_timeout(&mut self, timeout: Option<u16>) {
        self.choice.tap_timeout = timeout;
    }

    /// Give the tap-hold its own hold timeout, `None` for the preset's; at least 1, which is the least kanata takes.
    pub fn set_hold_timeout(&mut self, timeout: Option<u16>) {
        self.choice.hold_timeout = timeout.map(|t| t.max(1));
    }

    /// Wait for typing to pause `ms` milliseconds before the tap-hold can be a hold; 0 turns it off (#68).
    pub fn set_prior_idle(&mut self, ms: u16) {
        self.choice.prior_idle = (ms > 0).then_some(ms);
    }

    /// Give the tap-dance its own timeout, `None` for the default; at least 1 (#71).
    pub fn set_dance_timeout(&mut self, timeout: Option<u16>) {
        self.choice.dance_timeout = timeout
            .map(|t| t.max(1))
            .filter(|t| *t != TAP_DANCE_TIMEOUT);
    }

    /// The timeout the tap-dance gets: its own, else [`TAP_DANCE_TIMEOUT`].
    #[must_use]
    pub fn dance_timeout(&self) -> u16 {
        self.choice.dance_timeout.unwrap_or(TAP_DANCE_TIMEOUT)
    }

    /// Whether pressing the caps-word again ends it, or not.
    pub fn set_caps_toggle(&mut self, toggle: bool) {
        self.choice.caps_toggle = toggle;
    }

    /// Give the caps-word its own timeout, `None` for the default; at least 1 (#71).
    pub fn set_caps_timeout(&mut self, timeout: Option<u16>) {
        self.choice.caps_timeout = timeout
            .map(|t| t.max(1))
            .filter(|t| *t != CAPS_WORD_TIMEOUT);
    }

    /// The timeout the caps-word gets: its own, else [`CAPS_WORD_TIMEOUT`].
    #[must_use]
    pub fn caps_timeout(&self) -> u16 {
        self.choice.caps_timeout.unwrap_or(CAPS_WORD_TIMEOUT)
    }

    /// Give the one-shot its own timeout, `None` for the preset's; at least 1.
    pub fn set_one_shot_timeout(&mut self, timeout: Option<u16>) {
        self.choice.one_shot_timeout = timeout.map(|t| t.max(1));
    }

    /// Whether the key has timings of its own where its kind has any: a tap-hold's tap or hold timeout, a one-shot's timeout.
    #[must_use]
    pub fn has_own_timings(&self) -> bool {
        match self.choice.kind {
            Kind::TapHold => {
                self.choice.tap_timeout.is_some()
                    || self.choice.hold_timeout.is_some()
                    || self.choice.prior_idle.is_some()
            }
            Kind::OneShot => self.choice.one_shot_timeout.is_some(),
            Kind::TapDance => self.choice.dance_timeout.is_some(),
            Kind::CapsWord => self.choice.caps_timeout.is_some(),
            Kind::MouseWheel => {
                self.choice.wheel_interval.is_some() || self.choice.wheel_distance.is_some()
            }
            Kind::MouseMove => {
                self.choice.move_interval.is_some() || self.choice.move_distance.is_some()
            }
            _ => false,
        }
    }

    /// Give the wheel or the pointer action its own interval in ms, `None` for the preset's; at least 1.
    pub fn set_mouse_interval(&mut self, interval: Option<u16>) {
        let interval = interval.map(|t| t.max(1));
        match self.choice.kind {
            Kind::MouseWheel => self.choice.wheel_interval = interval,
            Kind::MouseMove => self.choice.move_interval = interval,
            _ => {}
        }
    }

    /// Give the wheel or the pointer action its own distance, `None` for the preset's; from 1 to
    /// [`MOUSE_MAX_DISTANCE`].
    pub fn set_mouse_distance(&mut self, distance: Option<u16>) {
        let distance = distance.map(|d| d.clamp(1, MOUSE_MAX_DISTANCE));
        match self.choice.kind {
            Kind::MouseWheel => self.choice.wheel_distance = distance,
            Kind::MouseMove => self.choice.move_distance = distance,
            _ => {}
        }
    }

    /// The interval the wheel or the pointer action gets: its own, else the preset's.
    #[must_use]
    pub fn mouse_interval(&self) -> u16 {
        let (own, preset) = match self.choice.kind {
            Kind::MouseMove => (self.choice.move_interval, self.editor.mouse.move_interval),
            _ => (self.choice.wheel_interval, self.editor.mouse.wheel_interval),
        };
        own.unwrap_or(preset)
    }

    /// The distance the wheel or the pointer action gets: its own, else the preset's.
    #[must_use]
    pub fn mouse_distance(&self) -> u16 {
        let (own, preset) = match self.choice.kind {
            Kind::MouseMove => (self.choice.move_distance, self.editor.mouse.move_distance),
            _ => (self.choice.wheel_distance, self.editor.mouse.wheel_distance),
        };
        own.unwrap_or(preset)
    }

    /// Give the wheel and the pointer actions the preset's values again.
    pub fn clear_mouse_timings(&mut self) {
        self.choice.wheel_interval = None;
        self.choice.wheel_distance = None;
        self.choice.move_interval = None;
        self.choice.move_distance = None;
    }

    /// Choose the mouse button.
    pub fn set_button(&mut self, button: MouseButton) {
        self.choice.button = button;
    }

    /// Choose the direction of the wheel or the pointer.
    pub fn set_direction(&mut self, direction: MouseDirection) {
        self.choice.direction = direction;
    }

    /// Type in the Unicode character, as the character itself or `U+` and its code. `false`, and no character chosen,
    /// for text that names none a key may type.
    pub fn set_unicode_text(&mut self, text: &str) -> bool {
        self.choice.codepoint = parse_codepoint(text);
        self.choice.codepoint.is_some()
    }

    /// The chosen Unicode character as text; empty before one is chosen.
    #[must_use]
    pub fn unicode_text(&self) -> String {
        self.choice
            .codepoint
            .and_then(unicode_char)
            .map_or_else(String::new, String::from)
    }

    /// The code of the chosen Unicode character, `U+1F686`; empty before one is chosen.
    #[must_use]
    pub fn unicode_code(&self) -> String {
        self.choice
            .codepoint
            .filter(|c| unicode_char(*c).is_some())
            .map_or_else(String::new, |c| format!("U+{c:04X}"))
    }

    /// What a Unicode action needs from the application that gets the character, for the panel to say.
    #[must_use]
    pub fn unicode_limitation() -> Message {
        Message::UnicodeLimitation
    }

    /// The timeout the one-shot gets: its own, else the preset's.
    #[must_use]
    pub fn one_shot_timeout(&self) -> u16 {
        self.choice
            .one_shot_timeout
            .unwrap_or(self.editor.one_shot_timeout)
    }

    /// The tap repeat timeout the tap-hold gets: its own, else the preset's.
    #[must_use]
    pub fn tap_timeout(&self) -> u16 {
        self.choice
            .tap_timeout
            .unwrap_or(self.editor.timings.tap_timeout)
    }

    /// The hold timeout the tap-hold gets: its own, else the preset's.
    #[must_use]
    pub fn hold_timeout(&self) -> u16 {
        self.choice
            .hold_timeout
            .unwrap_or(self.editor.timings.hold_timeout)
    }

    /// Give the next delay step `ms` milliseconds, from 1 to [`MACRO_MAX_DELAY_MS`].
    pub fn set_delay(&mut self, ms: u16) {
        self.choice.delay = ms.clamp(1, MACRO_MAX_DELAY_MS);
    }

    /// The step the output key and the modifiers held are: a key, or a key with modifiers; `None` before a key is picked.
    fn key_step(&self) -> Option<MacroStep> {
        let code = self
            .choice
            .key
            .filter(|code| keys::kanata_name(*code).is_some())?;
        Some(if self.choice.mods.is_empty() {
            MacroStep::Key { code }
        } else {
            MacroStep::KeyWithMods {
                mods: self.choice.mods.clone(),
                code,
            }
        })
    }

    /// The steps of the kind being edited: a tap-dance's, or a macro's.
    fn list(&self) -> &Vec<MacroStep> {
        if self.choice.kind == Kind::TapDance {
            &self.choice.dance
        } else {
            &self.choice.steps
        }
    }

    fn list_mut(&mut self) -> &mut Vec<MacroStep> {
        if self.choice.kind == Kind::TapDance {
            &mut self.choice.dance
        } else {
            &mut self.choice.steps
        }
    }

    /// Whether the list of steps has as many as it can: a macro's, or a tap-dance's.
    #[must_use]
    pub fn macro_is_full(&self) -> bool {
        let most = if self.choice.kind == Kind::TapDance {
            TAP_DANCE_MAX_STEPS
        } else {
            MACRO_MAX_STEPS
        };
        self.list().len() >= most
    }

    /// Whether the steps can wait: a macro's can, a tap-dance's are keys only.
    #[must_use]
    pub fn has_delays(&self) -> bool {
        self.choice.kind != Kind::TapDance
    }

    /// Add the output key, with the modifiers held, as the macro's last step. `false` when no key is picked or the macro
    /// is full.
    pub fn add_key_step(&mut self) -> bool {
        match self.key_step() {
            Some(step) if !self.macro_is_full() => {
                self.list_mut().push(step);
                true
            }
            _ => false,
        }
    }

    /// While a macro or a tap-dance is recorded (#69, ADR 0039), the key with XKB keycode `xkb_keycode` went down, as the
    /// keyboard sent it (kanata is stopped). A key that is not a modifier is a step, with the modifiers held then; a
    /// modifier waits for its release. Whether a step was added: not for a modifier, a key kanata has no name for, or a
    /// full list.
    pub fn record_press(&mut self, xkb_keycode: u32) -> bool {
        let Some(code) = evdev(xkb_keycode).filter(|code| keys::kanata_name(*code).is_some())
        else {
            return false;
        };
        if let Some(modifier) = modifier_of(code) {
            self.recorder.held.insert(modifier);
            self.recorder.lone = Some(code);
            return false;
        }
        self.recorder.lone = None;
        let step = if self.recorder.held.is_empty() {
            MacroStep::Key { code }
        } else {
            MacroStep::KeyWithMods {
                mods: self.recorder.held.clone(),
                code,
            }
        };
        self.push_recorded(step)
    }

    /// While recording, the key with XKB keycode `xkb_keycode` went up. A modifier pressed and released with no other key
    /// between is a step of its own. Whether a step was added.
    pub fn record_release(&mut self, xkb_keycode: u32) -> bool {
        let Some((code, modifier)) =
            evdev(xkb_keycode).and_then(|code| modifier_of(code).map(|m| (code, m)))
        else {
            return false;
        };
        self.recorder.held.remove(&modifier);
        if self.recorder.lone.take() == Some(code) {
            return self.push_recorded(MacroStep::Key { code });
        }
        false
    }

    /// A recording starts or ends: no modifier is held.
    pub fn reset_recorder(&mut self) {
        self.recorder = Recorder::default();
    }

    /// Adds a recorded step to the macro's or the tap-dance's list, when the choice is one and the list is not full.
    fn push_recorded(&mut self, step: MacroStep) -> bool {
        if !matches!(self.choice.kind, Kind::Macro | Kind::TapDance) || self.macro_is_full() {
            return false;
        }
        self.list_mut().push(step);
        true
    }

    /// Add a delay of the chosen length as the macro's last step. `false` when the macro is full.
    pub fn add_delay_step(&mut self) -> bool {
        if self.macro_is_full() || !self.has_delays() {
            return false;
        }
        self.choice.steps.push(MacroStep::Delay {
            ms: self.choice.delay,
        });
        true
    }

    /// Select the step `at`: its delay is loaded into the delay field, its key and modifiers into the output key and the
    /// modifiers held, ready to change it. `false` for a step that is not there.
    pub fn select_step(&mut self, at: usize) -> bool {
        match self.list().get(at).cloned() {
            Some(MacroStep::Delay { ms }) => self.choice.delay = ms,
            Some(MacroStep::Key { code }) => {
                self.choice.key = Some(code);
                self.choice.mods.clear();
            }
            Some(MacroStep::KeyWithMods { mods, code }) => {
                self.choice.key = Some(code);
                self.choice.mods = mods;
            }
            None => return false,
        }
        true
    }

    /// Change the step `at`: a delay takes the chosen length, a key the output key and the modifiers held. `false` for a
    /// step that is not there, or a key step with no key picked.
    pub fn change_step(&mut self, at: usize) -> bool {
        let Some(old) = self.list().get(at) else {
            return false;
        };
        let new = if matches!(old, MacroStep::Delay { .. }) {
            Some(MacroStep::Delay {
                ms: self.choice.delay,
            })
        } else {
            self.key_step()
        };
        let Some(new) = new else {
            return false;
        };
        self.list_mut()[at] = new;
        true
    }

    /// Move the step `at` one place earlier, or later with `later`. `false` at either end, or for a step not there.
    pub fn move_step(&mut self, at: usize, later: bool) -> bool {
        let to = if later {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        match to {
            Some(to) if at < self.list().len() && to < self.list().len() => {
                self.list_mut().swap(at, to);
                true
            }
            _ => false,
        }
    }

    /// Take the step `at` out of the macro. `false` for a step that is not there.
    pub fn remove_step(&mut self, at: usize) -> bool {
        if at < self.list().len() {
            self.list_mut().remove(at);
            true
        } else {
            false
        }
    }

    /// The macro's steps in words, in the user's layout.
    #[must_use]
    pub fn steps(&self) -> Vec<Message> {
        let cap = |code: u16| self.editor.key_name(code);
        self.list()
            .iter()
            .map(|step| match step {
                MacroStep::Key { code } => cap(*code),
                MacroStep::KeyWithMods { mods, code } => chord(mods, cap(*code)),
                MacroStep::Delay { ms } => Message::MacroDelayStep { ms: *ms },
            })
            .collect()
    }

    /// What a macro is limited to, for the panel to say.
    #[must_use]
    pub fn macro_limits() -> Message {
        Message::MacroLimits {
            steps: u32::try_from(MACRO_MAX_STEPS).unwrap_or(u32::MAX),
            delay: MACRO_MAX_DELAY_MS,
        }
    }

    /// What a tap-dance is limited to, for the panel to say.
    #[must_use]
    pub fn tap_dance_limits() -> Message {
        Message::TapDanceLimits {
            min: u32::try_from(TAP_DANCE_MIN_STEPS).unwrap_or(u32::MAX),
            max: u32::try_from(TAP_DANCE_MAX_STEPS).unwrap_or(u32::MAX),
        }
    }

    /// Pick the output key with evdev `code`. A key kanata has no name for is ignored. On a key that does what it does by
    /// default this remaps it.
    pub fn pick(&mut self, code: u16) -> bool {
        if keys::kanata_name(code).is_none() {
            return false;
        }
        self.choice.key = Some(code);
        if self.choice.kind == Kind::Reset {
            self.choice.kind = Kind::Key;
        }
        true
    }

    /// Pick the output key that was pressed, by its XKB keycode, which is the evdev code plus 8. While kanata runs it
    /// grabs the keyboard, so this is kanata's output and not the physical key ([`Message::PressItNote`]).
    pub fn press(&mut self, xkb_keycode: u32) -> bool {
        xkb_keycode
            .checked_sub(8)
            .and_then(|code| u16::try_from(code).ok())
            .is_some_and(|code| self.pick(code))
    }

    /// Hold `modifier` with the output key, or not.
    pub fn toggle(&mut self, modifier: Modifier) {
        if !self.choice.mods.remove(&modifier) {
            self.choice.mods.insert(modifier);
        }
    }

    /// Point the layer action at `layer`, if it is a target.
    pub fn set_layer(&mut self, layer: LayerId) {
        if self.editor.targets.iter().any(|t| t.id == layer) {
            self.choice.layer = Some(layer);
        }
    }

    /// The action to send; `None` while the choice is not complete, or points at a layer that is not a target.
    #[must_use]
    pub fn action(&self) -> Option<Action> {
        let action = self.choice.action()?;
        action
            .target()
            .is_none_or(|id| self.editor.targets.iter().any(|t| t.id == id))
            .then_some(action)
    }

    /// The name in full of the chosen output key; `None` before one is picked.
    #[must_use]
    pub fn output(&self) -> Option<Message> {
        Some(self.editor.key_name(self.choice.key?))
    }

    /// What the panel calls each of [`MODIFIERS`].
    #[must_use]
    pub fn modifier_names() -> Vec<Message> {
        MODIFIERS
            .iter()
            .map(|m| Message::Key(modifier_cap(*m)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
