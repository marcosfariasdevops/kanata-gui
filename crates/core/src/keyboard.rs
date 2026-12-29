//! The keyboard view (#17): what a frontend draws of the active preset on its physical layout.
//!
//! [`KeyboardView::new`] takes the layout's geometry ([`crate::layout`]), what each key types in the user's XKB layout
//! ([`crate::xkb`]) and the active preset, and gives, per key, its rectangles, its label, its action on the shown layer,
//! whether it is remapped or transparent, what a screen reader calls it and which key the arrow keys move to from it; and
//! for an app preset the tabs of its layers (#20), with what each offers, its chords (#43) and its leader sequences (#70). A frontend only draws it:
//! every decision about what a key, a tab or a chord shows is here.

use crate::key_edit::{Choice, Editor, Kind, Target, button_message, direction_message};
use crate::key_picker;
use crate::keys;
use crate::layout::{Layout, Rect};
use crate::preset::{Action, Chord, Hold, LayerId, Modifier, Preset, Sequence, unicode_char};
use crate::text::{self, Cap, Message};
use crate::xkb::Labels;
use std::collections::BTreeSet;

/// How far two centres may differ and still count as level, in key units.
const EPS: f32 = 1e-3;

/// The keys the arrow keys move to from a key, by index in [`KeyboardView::keys`]; `None` at the edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Neighbours {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub up: Option<usize>,
    pub down: Option<usize>,
}

/// One key as the view shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyView {
    /// The evdev code.
    pub code: u16,
    /// The main rectangle, in key units; the label sits in it.
    pub rect: Rect,
    /// The second rectangle of an L-shaped key, in the same units.
    pub extra: Option<Rect>,
    /// What the cap says.
    pub label: Message,
    /// What the key does on the shown layer, when that is not what its cap says.
    pub action: Option<Message>,
    /// The key does something else than its cap says, on the shown layer.
    pub remapped: bool,
    /// The shown layer is not the base layer and leaves the key transparent: the base layer's action is what it does.
    pub transparent: bool,
    /// What a screen reader calls the key: its label, and its action when remapped.
    pub name: Message,
    /// kanata's name of the key, as a config names it; its code where kanata has none.
    pub kanata_name: String,
    /// The key's own action on the shown layer, as the key edit panel opens on it (#19); the reset to the default for a
    /// key the layer leaves as it is.
    pub choice: Choice,
    pub neighbours: Neighbours,
}

/// One layer of an app preset, as its tab shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerTab {
    pub id: LayerId,
    /// The user's own name, shown as it is.
    pub name: String,
    /// The keys show this layer's actions.
    pub shown: bool,
    /// kanata's active layer is this one, while the preset shown is what kanata runs; the session sets it (#22).
    pub active: bool,
    /// The place a move one tab to the left or right takes the layer to; `None` where it cannot move that way (the base
    /// layer stays first).
    pub move_left: Option<usize>,
    pub move_right: Option<usize>,
    /// The layer can be deleted: it is not the base layer.
    pub deletable: bool,
    /// What is asked before the layer is deleted, when keys point at it; a delete resets them.
    pub delete_question: Option<Message>,
}

/// The keyboard: its size in key units and its keys in row-major order.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyboardView {
    /// The width and height every rectangle fits in, from the origin.
    pub width: f32,
    pub height: f32,
    /// The name of the layer whose actions the keys show, as the preset names it; `None` without an app preset.
    pub layer: Option<String>,
    /// What the user is told about the view, when there is something to tell.
    pub note: Option<Message>,
    /// The tabs of the app preset's layers, in the preset's order; empty without an app preset.
    pub layers: Vec<LayerTab>,
    /// What the key edit panel offers on the shown layer ([`crate::key_edit`]); `None` without an app preset, whose keys
    /// cannot be changed.
    pub editor: Option<Editor>,
    pub keys: Vec<KeyView>,
    /// The app preset's chords (#43), in the list's order; empty without an app preset.
    pub chords: Vec<ChordView>,
    /// What the key edit panel offers for a chord's action: every layer as a target, and no reset, since a chord cannot
    /// be transparent; `None` without an app preset.
    pub chord_editor: Option<Editor>,
    /// The app preset's leader sequences (#70), in the list's order; empty without an app preset.
    pub sequences: Vec<SequenceView>,
    /// What the user is told of the sequences: there are some, but no key is the leader key that starts one.
    pub sequences_note: Option<Message>,
}

/// A leader sequence of the app preset (#70), as the list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct SequenceView {
    pub sequence: Sequence,
    /// Its keys, in order, in words.
    pub keys: Message,
    /// What it does, in words.
    pub action: Message,
}

/// A chord of the app preset (#43), as the list beside the keyboard shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChordView {
    pub chord: Chord,
    /// Its keys, pressed together, in words.
    pub keys: Message,
    /// What it does, in words.
    pub action: Message,
    /// What the user is warned of: a key of the chord is a tap-hold on a layer, which the chord may take the hold from.
    pub warning: Option<Message>,
    /// Whether the chord is on, per layer of the preset, in the preset's order.
    pub layers: Vec<bool>,
}

/// Whose actions the keys show.
#[derive(Clone, Copy, Debug)]
pub enum Mappings<'a> {
    /// An app preset, on the layer `layer`, or on its base layer for none or one the preset does not have.
    Preset {
        preset: &'a Preset,
        layer: Option<LayerId>,
    },
    /// A preset written as a config: its actions are kanata's to read, and the app does not parse a config.
    Text,
    /// No preset yet: every key does what its cap says, as with the default preset.
    Identity,
}

impl KeyboardView {
    /// The view of `layout` with the caps of `labels` and the actions of `mappings`.
    #[must_use]
    pub fn new(layout: &Layout, labels: &Labels, mappings: Mappings<'_>) -> Self {
        let shown = match mappings {
            Mappings::Preset { preset, layer } => shown_layer(preset, layer),
            Mappings::Text | Mappings::Identity => None,
        };
        let mut keys: Vec<KeyView> = layout
            .keys
            .iter()
            .map(|key| {
                let label = cap(labels, key.code);
                let action = shown.and_then(|(preset, at)| {
                    describe(effective(preset, at, key.code), labels, preset)
                });
                let transparent =
                    shown.is_some_and(|(preset, at)| at > 0 && own(preset, at, key.code).is_none());
                let name = action.as_ref().map_or_else(
                    || label.clone(),
                    |action| Message::KeyRemapped {
                        key: words(&label),
                        action: words(action),
                    },
                );
                let name = if transparent {
                    Message::KeyTransparent { key: words(&name) }
                } else {
                    name
                };
                let choice = Choice::of(
                    shown
                        .and_then(|(preset, at)| own(preset, at, key.code))
                        .unwrap_or(&Action::Passthrough),
                );
                KeyView {
                    kanata_name: keys::kanata_name(key.code)
                        .map_or_else(|| key.code.to_string(), str::to_owned),
                    choice,
                    code: key.code,
                    rect: key.rect(),
                    extra: key.extra,
                    label,
                    remapped: action.is_some(),
                    transparent,
                    action,
                    name,
                    neighbours: Neighbours::default(),
                }
            })
            .collect();
        let rects: Vec<Rect> = keys.iter().map(|k| k.rect).collect();
        for (at, key) in keys.iter_mut().enumerate() {
            key.neighbours = neighbours(&rects, at);
        }
        let all = layout.keys.iter().flat_map(crate::layout::Key::rects);
        let (width, height) = all.fold((0.0_f32, 0.0_f32), |(w, h), r| {
            (w.max(r.x + r.w), h.max(r.y + r.h))
        });
        let mut view = Self {
            width,
            height,
            layer: shown.map(|(preset, at)| preset.layers[at].name.clone()),
            note: matches!(mappings, Mappings::Text).then_some(Message::KeyboardTextPreset),
            layers: shown.map_or_else(Vec::new, |(preset, at)| tabs(preset, at)),
            editor: shown
                .map(|(preset, at)| editor(preset, at).with_keys(key_picker::choices(labels))),
            keys,
            chords: Vec::new(),
            chord_editor: shown
                .map(|(preset, _)| chord_editor(preset).with_keys(key_picker::choices(labels))),
            sequences: Vec::new(),
            sequences_note: None,
        };
        if let Some((preset, _)) = shown {
            view.chords = chord_views(preset, &view, labels);
            view.sequences = sequence_views(preset, &view, labels);
            view.sequences_note = (!preset.sequences.is_empty()
                && !preset.actions().any(|action| *action == Action::Leader))
            .then_some(Message::SequencesNoLeader);
        }
        view
    }
}

/// The preset's chords as the list shows them, their keys in the words of `view`.
fn chord_views(preset: &Preset, view: &KeyboardView, labels: &Labels) -> Vec<ChordView> {
    preset
        .chords
        .iter()
        .map(|chord| {
            let tap_hold = chord.keys.iter().copied().find(|code| {
                preset
                    .layers
                    .iter()
                    .any(|layer| matches!(layer.keys.get(code), Some(Action::TapHold { .. })))
            });
            ChordView {
                chord: chord.clone(),
                keys: crate::chords::together(view, chord.keys.iter().copied()),
                action: describe(&chord.action, labels, preset).unwrap_or(Message::ActionNothing),
                warning: tap_hold.map(|code| Message::ChordTapHold {
                    key: words(&cap(labels, code)),
                }),
                layers: preset
                    .layers
                    .iter()
                    .map(|layer| !chord.disabled_layers.contains(&layer.id))
                    .collect(),
            }
        })
        .collect()
}

/// The preset's leader sequences as the list shows them, their keys in the words of `view`.
fn sequence_views(preset: &Preset, view: &KeyboardView, labels: &Labels) -> Vec<SequenceView> {
    preset
        .sequences
        .iter()
        .map(|sequence| SequenceView {
            sequence: sequence.clone(),
            keys: crate::chords::in_order(view, sequence.keys.iter().copied()),
            action: describe(&sequence.action, labels, preset).unwrap_or(Message::ActionNothing),
        })
        .collect()
}

/// What the key edit panel offers for a chord's action: every layer as a target, and no reset.
fn chord_editor(preset: &Preset) -> Editor {
    let targets = preset
        .layers
        .iter()
        .map(|layer| Target {
            id: layer.id,
            name: layer.name.clone(),
        })
        .collect();
    let mut editor = Editor::new(true, targets, preset.tap_hold, preset.one_shot_timeout)
        .with_mouse(preset.mouse);
    editor.kinds.retain(|kind| *kind != Kind::Reset);
    editor
}

/// The preset and the index of the layer shown: `layer` when the preset has it, else the base layer. `None` for a
/// preset without layers.
fn shown_layer(preset: &Preset, layer: Option<LayerId>) -> Option<(&Preset, usize)> {
    if preset.layers.is_empty() {
        return None;
    }
    let at = layer.and_then(|id| preset.layer_at(id)).unwrap_or(0);
    Some((preset, at))
}

/// The tabs of the preset's layers, the one at `shown` shown.
fn tabs(preset: &Preset, shown: usize) -> Vec<LayerTab> {
    let last = preset.layers.len() - 1;
    preset
        .layers
        .iter()
        .enumerate()
        .map(|(at, layer)| {
            let references = preset.references(layer.id);
            LayerTab {
                id: layer.id,
                name: layer.name.clone(),
                shown: at == shown,
                active: false,
                move_left: (at > 1).then(|| at - 1),
                move_right: (at > 0 && at < last).then_some(at + 1),
                deletable: at > 0,
                delete_question: (at > 0 && references > 0).then(|| Message::DeleteLayerQuestion {
                    layer: layer.name.clone(),
                    count: u32::try_from(references).unwrap_or(u32::MAX),
                }),
            }
        })
        .collect()
}

/// What the key edit panel offers on the layer at `shown`: the other layers as targets.
fn editor(preset: &Preset, shown: usize) -> Editor {
    let targets = preset
        .layers
        .iter()
        .enumerate()
        .filter(|(at, _)| *at != shown)
        .map(|(_, layer)| Target {
            id: layer.id,
            name: layer.name.clone(),
        })
        .collect();
    Editor::new(
        shown == 0,
        targets,
        preset.tap_hold,
        preset.one_shot_timeout,
    )
    .with_mouse(preset.mouse)
}

/// The layer's own action for the key, if it has one other than passthrough.
fn own(preset: &Preset, at: usize, code: u16) -> Option<&Action> {
    preset.layers[at]
        .keys
        .get(&code)
        .filter(|action| **action != Action::Passthrough)
}

/// What the key does on layer `at`: the layer's own action, or the base layer's where the layer leaves the key
/// transparent (the generated config delegates to the first layer, `kbd`).
fn effective(preset: &Preset, at: usize, code: u16) -> &Action {
    own(preset, at, code)
        .or_else(|| own(preset, 0, code))
        .unwrap_or(&Action::Passthrough)
}

/// The words of a message, translated, to go into another as a value.
pub(crate) fn words(message: &Message) -> String {
    text::show(message).text
}

/// What the cap of the key with this code says: what it types in the user's layout, else its name, else kanata's name
/// for it, else its code.
#[must_use]
pub fn cap(labels: &Labels, code: u16) -> Message {
    if let Some(typed) = labels.label(code) {
        return Message::KeyText {
            text: typed.to_owned(),
        };
    }
    if let Some(cap) = named(code) {
        return Message::Key(cap);
    }
    Message::KeyText {
        text: keys::kanata_name(code).map_or_else(|| code.to_string(), str::to_owned),
    }
}

/// The name of a key that types no text, by its evdev code (linux/input-event-codes.h).
pub(crate) fn named(code: u16) -> Option<Cap> {
    Some(match code {
        1 => Cap::Escape,
        14 => Cap::Backspace,
        15 => Cap::Tab,
        28 | 96 => Cap::Enter,
        29 | 97 => Cap::Ctrl,
        42 | 54 => Cap::Shift,
        56 | 100 => Cap::Alt,
        57 => Cap::Space,
        58 => Cap::CapsLock,
        // F1 to F10 are 59 to 68, F11 and F12 are 87 and 88, F13 to F24 are 183 to 194
        59..=68 => Cap::Function(u8::try_from(code - 58).ok()?),
        87 | 88 => Cap::Function(u8::try_from(code - 76).ok()?),
        183..=194 => Cap::Function(u8::try_from(code - 170).ok()?),
        69 => Cap::NumLock,
        70 => Cap::ScrollLock,
        99 => Cap::PrintScreen,
        102 => Cap::Home,
        103 => Cap::Up,
        104 => Cap::PageUp,
        105 => Cap::Left,
        106 => Cap::Right,
        107 => Cap::End,
        108 => Cap::Down,
        109 => Cap::PageDown,
        110 => Cap::Insert,
        111 => Cap::Delete,
        113 => Cap::Mute,
        114 => Cap::VolumeDown,
        115 => Cap::VolumeUp,
        116 => Cap::Power,
        119 => Cap::Pause,
        125 | 126 => Cap::Super,
        127 => Cap::Menu,
        140 => Cap::Calculator,
        142 => Cap::Sleep,
        143 => Cap::WakeUp,
        155 => Cap::Mail,
        158 => Cap::BrowserBack,
        159 => Cap::BrowserForward,
        161 => Cap::Eject,
        163 => Cap::NextTrack,
        164 => Cap::PlayPause,
        165 => Cap::PreviousTrack,
        172 => Cap::BrowserHome,
        224 => Cap::BrightnessDown,
        225 => Cap::BrightnessUp,
        226 => Cap::MediaPlayer,
        229 => Cap::KeyLightDown,
        230 => Cap::KeyLightUp,
        _ => return None,
    })
}

/// The cap of a modifier held in a chord, which says its side where kanata's prefix does.
pub(crate) const fn modifier_cap(modifier: Modifier) -> Cap {
    match modifier {
        Modifier::LeftCtrl => Cap::Ctrl,
        Modifier::RightCtrl => Cap::RightCtrl,
        Modifier::LeftShift => Cap::Shift,
        Modifier::RightShift => Cap::RightShift,
        Modifier::LeftAlt => Cap::Alt,
        Modifier::RightAlt => Cap::AltGr,
        Modifier::LeftMeta => Cap::Super,
        Modifier::RightMeta => Cap::RightSuper,
    }
}

/// A key with modifiers held, in words: each modifier before what follows it, in the order kanata's prefix writes them.
pub(crate) fn chord(mods: &BTreeSet<Modifier>, key: Message) -> Message {
    mods.iter().rev().fold(key, |key, held| Message::Chord {
        modifier: words(&Message::Key(modifier_cap(*held))),
        key: words(&key),
    })
}

/// An action in words; `None` for a key that does what its cap says.
fn describe(action: &Action, labels: &Labels, preset: &Preset) -> Option<Message> {
    let layer = |id: LayerId| {
        preset
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .map_or_else(|| id.0.to_string(), |layer| layer.name.clone())
    };
    let held = |hold: &Hold| match hold {
        Hold::Modifier { modifier } => words(&Message::Key(modifier_cap(*modifier))),
        Hold::Layer { layer: id } => words(&Message::ActionLayerWhileHeld { layer: layer(*id) }),
    };
    Some(match action {
        Action::Passthrough => return None,
        Action::Key { code } => cap(labels, *code),
        Action::KeyWithMods { mods, code } => chord(mods, cap(labels, *code)),
        Action::NoOp => Message::ActionNothing,
        Action::LayerWhileHeld { layer: id } => Message::ActionLayerWhileHeld { layer: layer(*id) },
        Action::LayerSwitch { layer: id } => Message::ActionLayerSwitch { layer: layer(*id) },
        Action::Macro { steps } => Message::ActionMacro {
            count: u32::try_from(steps.len()).unwrap_or(u32::MAX),
        },
        Action::TapDance { steps, .. } => Message::ActionTapDance {
            count: u32::try_from(steps.len()).unwrap_or(u32::MAX),
        },
        Action::CapsWord { .. } => Message::ActionCapsWord,
        Action::Leader => Message::ActionLeader,
        Action::OneShot { effect, .. } => Message::ActionOneShot {
            effect: held(effect),
        },
        Action::Unicode { codepoint } => Message::ActionUnicode {
            character: unicode_char(*codepoint).map_or_else(
                || format!("U+{codepoint:04X}"),
                |character| character.to_string(),
            ),
        },
        Action::MouseButton { button } => Message::ActionMouseButton {
            button: words(&button_message(*button)),
        },
        Action::MouseWheel { direction, .. } => Message::ActionMouseWheel {
            direction: words(&direction_message(*direction)),
        },
        Action::MouseMove { direction, .. } => Message::ActionMouseMove {
            direction: words(&direction_message(*direction)),
        },
        Action::TapHold { tap, hold, .. } => Message::ActionTapHold {
            tap: words(&cap(labels, *tap)),
            hold: held(hold),
        },
    })
}

/// The keys the arrow keys move to from `rects[at]`.
fn neighbours(rects: &[Rect], at: usize) -> Neighbours {
    Neighbours {
        left: nearest(rects, at, Direction::Left),
        right: nearest(rects, at, Direction::Right),
        up: nearest(rects, at, Direction::Up),
        down: nearest(rects, at, Direction::Down),
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// The key an arrow moves to from `rects[at]`: the nearest one that way whose span across the direction overlaps this
/// key's, else the nearest one that way at all; in a row or column of several, the one whose centre is closest.
fn nearest(rects: &[Rect], at: usize, direction: Direction) -> Option<usize> {
    let me = rects[at];
    let centre = |r: &Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (mx, my) = centre(&me);
    let spans = |a0: f32, a1: f32, b0: f32, b1: f32| a0 < b1 - EPS && b0 < a1 - EPS;
    let mut best: Option<((bool, f32, f32), usize)> = None;
    for (other, r) in rects.iter().enumerate() {
        let (cx, cy) = centre(r);
        // how far the key is that way, how far off to the side, and whether the two share a row (or a column)
        let (along, across, overlaps) = match direction {
            Direction::Left => (
                mx - cx,
                (cy - my).abs(),
                spans(r.y, r.y + r.h, me.y, me.y + me.h),
            ),
            Direction::Right => (
                cx - mx,
                (cy - my).abs(),
                spans(r.y, r.y + r.h, me.y, me.y + me.h),
            ),
            Direction::Up => (
                my - cy,
                (cx - mx).abs(),
                spans(r.x, r.x + r.w, me.x, me.x + me.w),
            ),
            Direction::Down => (
                cy - my,
                (cx - mx).abs(),
                spans(r.x, r.x + r.w, me.x, me.x + me.w),
            ),
        };
        if other == at || along <= EPS {
            continue;
        }
        // rows and columns are a quarter unit apart at the least: rounded to it, one row is one distance
        let score = (!overlaps, (along * 4.0).round(), across);
        if best.is_none_or(|(kept, _)| score < kept) {
            best = Some((score, other));
        }
    }
    best.map(|(_, other)| other)
}

#[cfg(test)]
mod tests;
