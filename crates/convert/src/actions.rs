//! The second pass (ADR 0030): what upstream's parser compiled, mapped to the model's actions layer by layer and key by
//! key. Only the keys of `defsrc` are read; a key the text does not list stays passthrough, as in the generated config.

use std::collections::{BTreeMap, BTreeSet};

use kanata_gui_core::keys;
use kanata_gui_core::layout::Layout;
use kanata_gui_core::preset::{
    self as model, CAPS_WORD_TIMEOUT, Hold, Layer, LayerId, Modifier, MouseButton, MouseDirection,
    MouseTimings, ONE_SHOT_TIMEOUT, Preset, TAP_DANCE_TIMEOUT, TapHoldTimings, TapHoldVariant,
};
use kanata_keyberon::action::{
    Action, HoldTapAction, HoldTapConfig, OneShot, OneShotEndConfig, SequenceEvent, TapDance,
    TapDanceConfig,
};
use kanata_keyberon::key_code::KeyCode;
use kanata_parser::cfg::{Cfg, new_from_str};
use kanata_parser::custom_action::{
    Btn, CapsWordCfg, CapsWordRepressBehaviour, CustomAction, MWheelDirection, MoveDirection,
};
use kanata_parser::keys::OsCode;

use crate::forms::push;
use crate::reason::Reason;

/// What the reading of a layer needs to know about the text as a whole.
struct Context {
    /// `delegate-to-first-layer` is set: a transparent key falls to the base layer, as the generated config has it.
    delegate: bool,
    /// Some key is a `layer-switch`, which makes another layer the one a transparent key falls through to.
    switches: bool,
}

/// A key's action as the model has it: `None` is passthrough. `Err` is what blocks it, in kanata's words.
type Mapped = Result<Option<model::Action>, String>;

/// The layers of `cfg` as the preset's layers, and the reasons it cannot be: a key outside the layout, an action the model
/// lacks.
pub fn read(
    cfg: &Cfg,
    layout: &Layout,
    (hands, named): (&BTreeMap<(String, u16), TapHoldVariant>, &BTreeSet<u16>),
    preset: &mut Preset,
    reasons: &mut Vec<Reason>,
) {
    let compiled = cfg.layout.b();
    // with process-unmapped-keys kanata lists every key as mapped, so the keys the text names are read from the text
    let mut listed: Vec<u16> = if cfg.options.process_unmapped_keys {
        named.iter().copied().collect()
    } else {
        cfg.mapped_keys
            .iter()
            .copied()
            .map(OsCode::as_u16)
            .collect()
    };
    listed.sort_unstable();
    for &code in &listed {
        if layout.keys.iter().all(|key| key.code != code) {
            push(reasons, Reason::Key(key_name(code)));
        }
    }
    let codes: Vec<u16> = layout
        .keys
        .iter()
        .map(|key| key.code)
        .filter(|code| listed.contains(code))
        .collect();
    let switches = compiled.layers.iter().any(|rows| {
        codes.iter().any(|&code| {
            matches!(
                rows[0].get(usize::from(code)),
                Some(Action::DefaultLayer(_))
            )
        })
    });
    let context = Context {
        delegate: cfg.options.delegate_to_first_layer,
        switches,
    };
    let mut layers = Vec::new();
    for (n, rows) in compiled.layers.iter().enumerate() {
        let name = cfg
            .layer_info
            .get(n)
            .map_or_else(|| format!("layer {n}"), |info| info.name.clone());
        let mut keys = BTreeMap::new();
        for &code in &codes {
            let Some(action) = rows[0].get(usize::from(code)) else {
                continue;
            };
            let hand = hands.get(&(name.clone(), code)).copied();
            match action_of(action, code, (n == 0, hand), &context) {
                Ok(Some(mapped)) => {
                    keys.insert(code, mapped);
                }
                Ok(None) => {}
                Err(what) => push(
                    reasons,
                    Reason::Action {
                        what,
                        layer: name.clone(),
                        key: key_name(code),
                    },
                ),
            }
        }
        let Ok(id) = u32::try_from(n) else { continue };
        layers.push(Layer {
            id: LayerId(id),
            name,
            keys,
        });
    }
    if !layers.is_empty() {
        preset.layers = layers;
    }
}

/// kanata's name of the key with this code, or the code when the table has no name for it.
fn key_name(code: u16) -> String {
    keys::kanata_name(code).map_or_else(|| format!("key {code}"), str::to_owned)
}

/// The model's action for one compiled action, on the key `code` of the base layer or another.
fn action_of<'a>(
    action: &Action<'a, &'a CustomAction>,
    code: u16,
    (base, hand): (bool, Option<TapHoldVariant>),
    context: &Context,
) -> Mapped {
    Ok(Some(match action {
        Action::NoOp => model::Action::NoOp,
        Action::Trans => {
            return if !base && context.switches && !context.delegate {
                Err(
                    "a transparent key, which needs delegate-to-first-layer after a layer-switch"
                        .to_owned(),
                )
            } else {
                Ok(None)
            };
        }
        Action::KeyCode(kc) => {
            let to = key_code(*kc)?;
            if base && to == code {
                return Ok(None);
            }
            model::Action::Key { code: to }
        }
        Action::MultipleKeyCodes(kcs) => chord(kcs)?,
        Action::Layer(n) => model::Action::LayerWhileHeld {
            layer: layer_id(*n)?,
        },
        Action::DefaultLayer(n) => model::Action::LayerSwitch {
            layer: layer_id(*n)?,
        },
        Action::HoldTap(tap_hold) => tap_hold_of(tap_hold, hand)?,
        Action::TapDance(dance) => tap_dance_of(dance)?,
        Action::OneShot(one_shot) => one_shot_of(one_shot)?,
        Action::Sequence { events } => macro_of(events)?,
        Action::Custom(custom) => custom_of(custom)?,
        other => return Err(describe(other)),
    }))
}

fn layer_id(n: usize) -> Result<LayerId, String> {
    u32::try_from(n)
        .map(LayerId)
        .map_err(|_| "a layer number out of range".to_owned())
}

/// The evdev code of a key, when the model can name it.
fn key_code(kc: KeyCode) -> Result<u16, String> {
    let code = kc as u16;
    if keys::kanata_name(code).is_some() {
        Ok(code)
    } else {
        Err(format!("the key {code}, which the model has no name for"))
    }
}

const fn modifier(kc: KeyCode) -> Option<Modifier> {
    match kc {
        KeyCode::LCtrl => Some(Modifier::LeftCtrl),
        KeyCode::RCtrl => Some(Modifier::RightCtrl),
        KeyCode::LShift => Some(Modifier::LeftShift),
        KeyCode::RShift => Some(Modifier::RightShift),
        KeyCode::LAlt => Some(Modifier::LeftAlt),
        KeyCode::RAlt => Some(Modifier::RightAlt),
        KeyCode::LGui => Some(Modifier::LeftMeta),
        KeyCode::RGui => Some(Modifier::RightMeta),
        _ => None,
    }
}

/// A key pressed with modifiers held (`S-a`): the keys of a chord, the last the key and the rest modifiers.
fn chord(kcs: &[KeyCode]) -> Result<model::Action, String> {
    let (last, held) = kcs
        .split_last()
        .ok_or_else(|| "a chord of no keys".to_owned())?;
    let mods: Option<BTreeSet<Modifier>> = held.iter().map(|kc| modifier(*kc)).collect();
    let mods = mods.ok_or_else(|| "several keys pressed together, not modifiers".to_owned())?;
    Ok(model::Action::KeyWithMods {
        mods,
        code: key_code(*last)?,
    })
}

/// A hold that is a modifier or a layer, which is all the model's tap-hold and one-shot have.
fn hold_of<'a>(action: &Action<'a, &'a CustomAction>, what: &str) -> Result<Hold, String> {
    match action {
        Action::KeyCode(kc) => modifier(*kc)
            .map(|modifier| Hold::Modifier { modifier })
            .ok_or_else(|| format!("{what} of a key that is not a modifier")),
        Action::Layer(n) => Ok(Hold::Layer {
            layer: layer_id(*n)?,
        }),
        _ => Err(format!(
            "{what} of something other than a modifier or a layer"
        )),
    }
}

fn tap_hold_of<'a>(
    tap_hold: &HoldTapAction<'a, &'a CustomAction>,
    hand: Option<TapHoldVariant>,
) -> Result<model::Action, String> {
    let variant = match (&tap_hold.config, hand) {
        (HoldTapConfig::Default, _) => TapHoldVariant::TapHold,
        (HoldTapConfig::HoldOnOtherKeyPress, _) => TapHoldVariant::TapHoldPress,
        (HoldTapConfig::PermissiveHold, _) => TapHoldVariant::TapHoldRelease,
        // the opposite-hand forms compile to a handler of kanata's own, which `hands.rs` found in the text
        (HoldTapConfig::Custom(_), Some(variant)) => variant,
        _ => {
            return Err("a tap-hold variant the app has no setting for".to_owned());
        }
    };
    // the timeout acts as the hold, but for the opposite-hand forms, whose default is the tap
    let on_timeout = if variant.needs_hands() {
        &tap_hold.tap
    } else {
        &tap_hold.hold
    };
    if tap_hold.timeout_action != *on_timeout || tap_hold.on_press_reset_timeout_to.is_some() {
        return Err("a tap-hold with a timeout action or a reset".to_owned());
    }
    let Action::KeyCode(tap) = tap_hold.tap else {
        return Err("a tap-hold whose tap is not a plain key".to_owned());
    };
    let defaults = TapHoldTimings::default();
    Ok(model::Action::TapHold {
        variant,
        tap: key_code(tap)?,
        hold: hold_of(&tap_hold.hold, "a tap-hold's hold")?,
        tap_timeout: (tap_hold.tap_hold_interval != defaults.tap_timeout)
            .then_some(tap_hold.tap_hold_interval),
        hold_timeout: (tap_hold.timeout != defaults.hold_timeout).then_some(tap_hold.timeout),
        prior_idle: tap_hold.require_prior_idle,
    })
}

/// A tap-dance: a key or a key with modifiers for each count of taps, and the time between taps.
fn tap_dance_of<'a>(dance: &TapDance<'a, &'a CustomAction>) -> Result<model::Action, String> {
    if dance.config != TapDanceConfig::Lazy {
        return Err("tap-dance-eager".to_owned());
    }
    let mut steps = Vec::new();
    for step in dance.actions {
        steps.push(match step {
            Action::KeyCode(kc) => model::MacroStep::Key {
                code: key_code(*kc)?,
            },
            Action::MultipleKeyCodes(kcs) => match chord(kcs)? {
                model::Action::KeyWithMods { mods, code } => {
                    model::MacroStep::KeyWithMods { mods, code }
                }
                _ => return Err("a tap-dance step of several keys".to_owned()),
            },
            _ => return Err("a tap-dance step that is not a key".to_owned()),
        });
    }
    if !model::dance_fits(&steps) {
        return Err(format!(
            "a tap-dance of fewer than {} or more than {} steps",
            model::TAP_DANCE_MIN_STEPS,
            model::TAP_DANCE_MAX_STEPS
        ));
    }
    Ok(model::Action::TapDance {
        steps,
        timeout: (dance.timeout != TAP_DANCE_TIMEOUT).then_some(dance.timeout),
    })
}

/// Whether a caps-word has the keys kanata's own `caps-word` has, which is all the model writes: asked of the parser, so
/// its lists are not copied here.
fn caps_word_is_plain(cfg: &CapsWordCfg) -> bool {
    let plain = new_from_str(
        "(defsrc a)\n(deflayer base (caps-word 1))\n",
        std::iter::empty().collect(),
    );
    let Ok(plain) = plain else { return false };
    let compiled = plain.layout.b();
    let Some(Action::Custom(CustomAction::CapsWord(own))) = compiled
        .layers
        .first()
        .and_then(|rows| rows[0].get(usize::from(OsCode::KEY_A.as_u16())))
    else {
        return false;
    };
    own.keys_to_capitalize == cfg.keys_to_capitalize && own.keys_nonterminal == cfg.keys_nonterminal
}

fn one_shot_of<'a>(one_shot: &OneShot<'a, &'a CustomAction>) -> Result<model::Action, String> {
    if !matches!(one_shot.end_config, OneShotEndConfig::EndOnFirstPress) {
        return Err(
            "a one-shot that ends on a release or a repress, not one-shot-press".to_owned(),
        );
    }
    Ok(model::Action::OneShot {
        effect: hold_of(one_shot.action, "a one-shot")?,
        timeout: (one_shot.timeout != ONE_SHOT_TIMEOUT).then_some(one_shot.timeout),
    })
}

/// A macro: the model's steps are a key tapped, a key tapped with modifiers held, and a wait; the compiled events are the
/// presses of a step in order, its releases in the reverse order, and a delay.
fn macro_of<'a>(events: &[SequenceEvent<'a, &'a CustomAction>]) -> Result<model::Action, String> {
    let events = match events.split_last() {
        Some((SequenceEvent::Complete, rest)) => rest,
        _ => events,
    };
    let mut steps = Vec::new();
    let mut at = 0;
    while at < events.len() {
        let (step, used) = macro_step(events, at)?;
        steps.push(step);
        at += used;
    }
    if model::macro_fits(&steps) {
        Ok(model::Action::Macro { steps })
    } else {
        Err(format!(
            "a macro of no steps, more than {} or with a delay over {} ms",
            model::MACRO_MAX_STEPS,
            model::MACRO_MAX_DELAY_MS
        ))
    }
}

/// The step that starts at `at`, and how many events it took.
fn macro_step<'a>(
    events: &[SequenceEvent<'a, &'a CustomAction>],
    at: usize,
) -> Result<(model::MacroStep, usize), String> {
    if let Some(SequenceEvent::Delay { duration }) = events.get(at) {
        let ms = u16::try_from(*duration).map_err(|_| "a macro delay out of range".to_owned())?;
        return Ok((model::MacroStep::Delay { ms }, 1));
    }
    let mut pressed = Vec::new();
    while let Some(SequenceEvent::Press(kc)) = events.get(at + pressed.len()) {
        pressed.push(*kc);
    }
    let after = at + pressed.len();
    let released = events
        .get(after..after + pressed.len())
        .is_some_and(|rest| {
            rest.iter().zip(pressed.iter().rev()).all(
                |(event, kc)| matches!(event, SequenceEvent::Release(released) if released == kc),
            )
        });
    let Some((last, held)) = pressed.split_last().filter(|_| released) else {
        return Err("a macro with something other than keys and delays".to_owned());
    };
    let code = key_code(*last)?;
    let step = if held.is_empty() {
        model::MacroStep::Key { code }
    } else {
        let mods: Option<BTreeSet<Modifier>> = held.iter().map(|kc| modifier(*kc)).collect();
        let mods =
            mods.ok_or_else(|| "a macro step of several keys that are not modifiers".to_owned())?;
        model::MacroStep::KeyWithMods { mods, code }
    };
    Ok((step, 2 * pressed.len()))
}

fn custom_of(custom: &CustomAction) -> Result<model::Action, String> {
    let defaults = MouseTimings::default();
    match custom {
        CustomAction::Unicode(c) => {
            let codepoint = u32::from(*c);
            model::unicode_char(codepoint)
                .map(|_| model::Action::Unicode { codepoint })
                .ok_or_else(|| "a unicode action of a control character".to_owned())
        }
        CustomAction::CapsWord(cfg) if caps_word_is_plain(cfg) => Ok(model::Action::CapsWord {
            toggle: cfg.repress_behaviour == CapsWordRepressBehaviour::Toggle,
            timeout: (cfg.timeout != CAPS_WORD_TIMEOUT).then_some(cfg.timeout),
        }),
        CustomAction::Mouse(button) => Ok(model::Action::MouseButton {
            button: match button {
                Btn::Left => MouseButton::Left,
                Btn::Right => MouseButton::Right,
                Btn::Mid => MouseButton::Middle,
                Btn::Forward => MouseButton::Forward,
                Btn::Backward => MouseButton::Back,
            },
        }),
        CustomAction::MWheel {
            direction,
            interval,
            distance,
            inertial_scroll_params: None,
        } => {
            mouse_fits(*interval, *distance)?;
            Ok(model::Action::MouseWheel {
                direction: match direction {
                    MWheelDirection::Up => MouseDirection::Up,
                    MWheelDirection::Down => MouseDirection::Down,
                    MWheelDirection::Left => MouseDirection::Left,
                    MWheelDirection::Right => MouseDirection::Right,
                },
                interval: (*interval != defaults.wheel_interval).then_some(*interval),
                distance: (*distance != defaults.wheel_distance).then_some(*distance),
            })
        }
        CustomAction::MoveMouse {
            direction,
            interval,
            distance,
        } => {
            mouse_fits(*interval, *distance)?;
            Ok(model::Action::MouseMove {
                direction: match direction {
                    MoveDirection::Up => MouseDirection::Up,
                    MoveDirection::Down => MouseDirection::Down,
                    MoveDirection::Left => MouseDirection::Left,
                    MoveDirection::Right => MouseDirection::Right,
                },
                interval: (*interval != defaults.move_interval).then_some(*interval),
                distance: (*distance != defaults.move_distance).then_some(*distance),
            })
        }
        other => Err(custom_word(other).to_owned()),
    }
}

/// The model's limits of a mouse wheel or pointer action.
fn mouse_fits(interval: u16, distance: u16) -> Result<(), String> {
    if interval >= 1 && model::mouse_distance_fits(distance) {
        Ok(())
    } else {
        Err("a mouse action with an interval or a distance out of range".to_owned())
    }
}

/// kanata's word for a custom action the model has no place for.
const fn custom_word(custom: &CustomAction) -> &'static str {
    match custom {
        CustomAction::Cmd(_) => "cmd",
        CustomAction::CmdLog(..) => "cmd-log",
        CustomAction::CmdOutputKeys(_) => "cmd-output-keys",
        CustomAction::PushMessage(_) => "push-msg",
        CustomAction::MouseTap(_) => "a mouse button tap",
        CustomAction::FakeKey { .. } => "a virtual key action (on-press)",
        CustomAction::FakeKeyOnRelease { .. } => "on-release",
        CustomAction::FakeKeyOnIdle(_) | CustomAction::FakeKeyOnPhysicalIdle(_) => "on-idle",
        CustomAction::FakeKeyHoldForDuration(_) => "hold-for-duration",
        CustomAction::Delay(_) | CustomAction::DelayOnRelease(_) => "a delay outside a macro",
        CustomAction::MWheel { .. } => "mwheel-accel",
        CustomAction::MWheelNotch { .. } => "mwheel-notch",
        CustomAction::MoveMouseAccel { .. } => "movemouse-accel",
        CustomAction::MoveMouseSpeed { .. } => "movemouse-speed",
        CustomAction::SequenceCancel
        | CustomAction::SequenceLeader(..)
        | CustomAction::SequenceNoerase(_) => "a sequence action",
        CustomAction::LiveReload
        | CustomAction::LiveReloadNext
        | CustomAction::LiveReloadPrev
        | CustomAction::LiveReloadNum(_)
        | CustomAction::LiveReloadFile(_) => "lrld",
        CustomAction::Repeat => "rpt",
        CustomAction::CancelMacroOnRelease | CustomAction::CancelMacroOnNextPress(_) => {
            "a macro that cancels"
        }
        CustomAction::DynamicMacroRecord(_)
        | CustomAction::DynamicMacroRecordStop(_)
        | CustomAction::DynamicMacroPlay(_) => "dynamic-macro",
        CustomAction::SendArbitraryCode(_) => "arbitrary-code",
        CustomAction::CapsWord(_) => "caps-word-custom",
        CustomAction::SetMouse { .. } => "setmouse",
        CustomAction::Unmodded { .. } => "unmod",
        CustomAction::Unshifted { .. } => "unshift",
        CustomAction::ReverseReleaseOrder => "reverse-release-order",
        CustomAction::ClipboardSet(_)
        | CustomAction::ClipboardCmdSet(_)
        | CustomAction::ClipboardSave(_)
        | CustomAction::ClipboardRestore(_)
        | CustomAction::ClipboardSaveSet(..)
        | CustomAction::ClipboardSaveCmdSet(..)
        | CustomAction::ClipboardSaveSwap(..) => "a clipboard action",
        CustomAction::Unicode(_) | CustomAction::Mouse(_) | CustomAction::MoveMouse { .. } => {
            "an action"
        }
    }
}

/// kanata's word for an action the model has no place for.
fn describe<'a>(action: &Action<'a, &'a CustomAction>) -> String {
    match action {
        Action::MultipleActions(_) => "several actions on one key (multi)",
        Action::RepeatableSequence { .. } => "macro-repeat",
        Action::CancelSequences => "a sequence cancel",
        Action::ReleaseState(_) => "a release action",
        Action::HoldTap(_) => "a tap-hold",
        Action::OneShot(_) | Action::OneShotIgnoreEventsTicks(_) => {
            "a one-shot other than one-shot-press"
        }
        Action::TapDance(_) => "a tap-dance",
        Action::Chords(_) => "a chord (defchords)",
        Action::Repeat => "rpt",
        Action::Fork(_) => "fork",
        Action::Switch(_) => "switch",
        Action::Src => "a key of defsrc",
        Action::Custom(custom) => custom_word(custom),
        Action::NoOp
        | Action::Trans
        | Action::KeyCode(_)
        | Action::MultipleKeyCodes(_)
        | Action::Layer(_)
        | Action::DefaultLayer(_)
        | Action::Sequence { .. } => "an action",
    }
    .to_owned()
}
