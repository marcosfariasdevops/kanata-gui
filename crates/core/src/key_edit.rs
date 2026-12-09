//! The key edit panel (#19): what the user can make a key of the shown layer do, and the action a choice gives.
//!
//! A frontend opens a [`Panel`] on a key of the [`KeyboardView`] (the key the user clicked or focused and activated), lets
//! the user change its [`Choice`] through the panel's methods, and sends [`Panel::action`] to the session as the key's
//! new action on the shown layer. The panel offers the actions of #10: another key, a key with modifiers, nothing
//! (`XX`), a layer while held (`layer-while-held`), a switch to a layer (`layer-switch`) and the reset to the default
//! (the key itself on the base layer, transparent `_` on another), and a tap-hold (#33): a key when tapped, a modifier or
//! a layer while held, of one of the [`TapHoldVariant`]s, with the preset's timings or its own, and a one-shot (#34): the next
//! key press gets a modifier or lands on a layer, within the preset's timeout or the key's own. A layer action points at
//! another layer of the preset, so it is offered only where the preset has one.

use crate::keyboard::{KeyboardView, modifier_cap};
use crate::keys;
use crate::preset::{Action, Hold, LayerId, Modifier, TapHoldTimings, TapHoldVariant};
use crate::text::Message;
use std::collections::BTreeSet;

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

/// The kinds of action the panel offers, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another key.
    Key,
    /// Another key with modifiers held.
    KeyWithMods,
    /// One key when tapped, a modifier or a layer when held.
    TapHold,
    /// The next key press gets a modifier, or lands on a layer.
    OneShot,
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
            Self::OneShot => Message::KindOneShot,
            Self::Disable => Message::KindDisable,
            Self::LayerWhileHeld => Message::KindLayerWhileHeld,
            Self::LayerSwitch => Message::KindLayerSwitch,
            Self::Reset => Message::KindReset,
        }
    }

    /// The kind needs an output key.
    #[must_use]
    pub const fn wants_key(self) -> bool {
        matches!(self, Self::Key | Self::KeyWithMods | Self::TapHold)
    }

    /// The kind needs a layer, whatever else it is given (a tap-hold's is its hold's: [`Panel::wants_layer`]).
    #[must_use]
    pub const fn wants_layer(self) -> bool {
        matches!(self, Self::LayerWhileHeld | Self::LayerSwitch)
    }
}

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
    /// The kinds of action offered, in order: the layer actions only where there is another layer to point at.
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
            Kind::Key,
            Kind::KeyWithMods,
            Kind::TapHold,
            Kind::OneShot,
            Kind::Disable,
            Kind::LayerWhileHeld,
            Kind::LayerSwitch,
            Kind::Reset,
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
        }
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
    /// A one-shot's own timeout; `None` is the preset's. What it applies is `hold`, `hold_modifier` and `layer`.
    pub one_shot_timeout: Option<u16>,
}

impl Choice {
    /// The choice that gives `action`.
    #[must_use]
    pub fn of(action: &Action) -> Self {
        let mut choice = Self {
            kind: Kind::Reset,
            key: None,
            mods: BTreeSet::new(),
            layer: None,
            variant: TapHoldVariant::TapHold,
            hold: HoldChoice::Modifier,
            hold_modifier: Modifier::LeftCtrl,
            tap_timeout: None,
            hold_timeout: None,
            one_shot_timeout: None,
        };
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
            Action::LayerWhileHeld { layer } => {
                choice.kind = Kind::LayerWhileHeld;
                choice.layer = Some(*layer);
            }
            Action::LayerSwitch { layer } => {
                choice.kind = Kind::LayerSwitch;
                choice.layer = Some(*layer);
            }
            Action::TapHold {
                variant,
                tap,
                hold,
                tap_timeout,
                hold_timeout,
            } => {
                choice.kind = Kind::TapHold;
                choice.variant = *variant;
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
            },
            Kind::OneShot => Action::OneShot {
                effect: self.held()?,
                timeout: self.one_shot_timeout,
            },
            Kind::Disable => Action::NoOp,
            Kind::LayerWhileHeld => Action::LayerWhileHeld { layer: self.layer? },
            Kind::LayerSwitch => Action::LayerSwitch { layer: self.layer? },
            Kind::Reset => Action::Passthrough,
        })
    }
}

/// The panel open on one key of the shown layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    /// The key changed, by evdev code.
    pub code: u16,
    /// What its cap says.
    pub label: Message,
    /// kanata's name of the key, as a config names it.
    pub kanata_name: String,
    /// The name of the shown layer, which the change goes to.
    pub layer: String,
    pub editor: Editor,
    pub choice: Choice,
}

impl Panel {
    /// The panel on the key with evdev `code` of `view`, its choice the key's action on the shown layer. `None` for a key
    /// the view does not have, or a view without an app preset, whose keys cannot be changed.
    #[must_use]
    pub fn open(view: &KeyboardView, code: u16) -> Option<Self> {
        let editor = view.editor.clone()?;
        let key = view.keys.iter().find(|key| key.code == code)?;
        Some(Self {
            code,
            label: key.label.clone(),
            kanata_name: key.kanata_name.clone(),
            layer: view.layer.clone().unwrap_or_default(),
            editor,
            choice: key.choice.clone(),
        })
    }

    /// The panel keeps its choice on a new view of the same key: the labels and the targets are the new view's.
    /// `false` when the new view no longer has the key or the layer, and the panel is to close.
    pub fn follow(&mut self, view: &KeyboardView) -> bool {
        let Some(mut fresh) = Self::open(view, self.code) else {
            return false;
        };
        if fresh.layer != self.layer {
            return false;
        }
        fresh.choice = self.choice.clone();
        if fresh.editor.kinds.contains(&fresh.choice.kind) {
            // a layer kind whose layer is gone points at the first target again
            fresh.set_kind(fresh.choice.kind);
        } else {
            fresh.choice.kind = Kind::Reset;
        }
        *self = fresh;
        true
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

    /// Give the one-shot its own timeout, `None` for the preset's; at least 1.
    pub fn set_one_shot_timeout(&mut self, timeout: Option<u16>) {
        self.choice.one_shot_timeout = timeout.map(|t| t.max(1));
    }

    /// Whether the key has timings of its own where its kind has any: a tap-hold's tap or hold timeout, a one-shot's timeout.
    #[must_use]
    pub fn has_own_timings(&self) -> bool {
        match self.choice.kind {
            Kind::TapHold => {
                self.choice.tap_timeout.is_some() || self.choice.hold_timeout.is_some()
            }
            Kind::OneShot => self.choice.one_shot_timeout.is_some(),
            _ => false,
        }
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

    /// Pick the output key with evdev `code`, as the on-screen keyboard does. A key kanata has no name for is ignored.
    pub fn pick(&mut self, code: u16) -> bool {
        if keys::kanata_name(code).is_none() {
            return false;
        }
        self.choice.key = Some(code);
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

    /// The chosen output key, as its cap says, in the view's labels; `None` before one is picked.
    #[must_use]
    pub fn output(&self, view: &KeyboardView) -> Option<Message> {
        let code = self.choice.key?;
        Some(view.keys.iter().find(|key| key.code == code).map_or_else(
            || Message::KeyText {
                text: keys::kanata_name(code).map_or_else(|| code.to_string(), str::to_owned),
            },
            |key| key.label.clone(),
        ))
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
