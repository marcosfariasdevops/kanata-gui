//! The keyboard view (#17): what a frontend draws of the active preset on its physical layout.
//!
//! [`KeyboardView::new`] takes the layout's geometry ([`crate::layout`]), what each key types in the user's XKB layout
//! ([`crate::xkb`]) and the active preset, and gives, per key, its rectangles, its label, its action on the shown layer,
//! whether it is remapped, what a screen reader calls it and which key the arrow keys move to from it. A frontend only
//! draws it: every decision about what a key shows is here.

use crate::kbd;
use crate::keys;
use crate::layout::{Layout, Rect};
use crate::preset::{Action, LayerId, Modifier, Preset};
use crate::text::{self, Cap, Message};
use crate::xkb::Labels;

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
    /// What a screen reader calls the key: its label, and its action when remapped.
    pub name: Message,
    pub neighbours: Neighbours,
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
    pub keys: Vec<KeyView>,
}

/// Whose actions the keys show.
#[derive(Clone, Copy, Debug)]
pub enum Mappings<'a> {
    /// An app preset, on the layer kanata reports active (by its kanata name), or on its base layer while kanata reports
    /// none or one the preset does not have.
    Preset {
        preset: &'a Preset,
        live_layer: Option<&'a str>,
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
            Mappings::Preset { preset, live_layer } => shown_layer(preset, live_layer),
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
                let name = action.as_ref().map_or_else(
                    || label.clone(),
                    |action| Message::KeyRemapped {
                        key: words(&label),
                        action: words(action),
                    },
                );
                KeyView {
                    code: key.code,
                    rect: key.rect(),
                    extra: key.extra,
                    label,
                    remapped: action.is_some(),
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
        Self {
            width,
            height,
            layer: shown.map(|(preset, at)| preset.layers[at].name.clone()),
            note: matches!(mappings, Mappings::Text).then_some(Message::KeyboardTextPreset),
            keys,
        }
    }
}

/// The preset and the index of the layer shown: the live one when the preset has it, else the base layer. `None` for a
/// preset without layers.
fn shown_layer<'a>(preset: &'a Preset, live: Option<&str>) -> Option<(&'a Preset, usize)> {
    if preset.layers.is_empty() {
        return None;
    }
    let at = live
        .and_then(|live| {
            kbd::layer_names(preset)
                .iter()
                .position(|name| name == live)
        })
        .unwrap_or(0);
    Some((preset, at))
}

/// What the key does on layer `at`: the layer's own action, or the base layer's where the layer leaves the key
/// transparent (the generated config delegates to the first layer, `kbd`).
fn effective(preset: &Preset, at: usize, code: u16) -> &Action {
    let own = |layer: usize| {
        preset.layers[layer]
            .keys
            .get(&code)
            .filter(|action| **action != Action::Passthrough)
    };
    own(at).or_else(|| own(0)).unwrap_or(&Action::Passthrough)
}

/// The words of a message, translated, to go into another as a value.
fn words(message: &Message) -> String {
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
fn named(code: u16) -> Option<Cap> {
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
        119 => Cap::Pause,
        125 | 126 => Cap::Super,
        127 => Cap::Menu,
        _ => return None,
    })
}

/// The cap of a modifier held in a chord, which says its side where kanata's prefix does.
const fn modifier(modifier: Modifier) -> Cap {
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

/// An action in words; `None` for a key that does what its cap says.
fn describe(action: &Action, labels: &Labels, preset: &Preset) -> Option<Message> {
    let layer = |id: LayerId| {
        preset
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .map_or_else(|| id.0.to_string(), |layer| layer.name.clone())
    };
    Some(match action {
        Action::Passthrough => return None,
        Action::Key { code } => cap(labels, *code),
        // each modifier before what follows it, in the order kanata's prefix writes them
        Action::KeyWithMods { mods, code } => {
            mods.iter()
                .rev()
                .fold(cap(labels, *code), |key, held| Message::Chord {
                    modifier: words(&Message::Key(modifier(*held))),
                    key: words(&key),
                })
        }
        Action::NoOp => Message::ActionNothing,
        Action::LayerWhileHeld { layer: id } => Message::ActionLayerWhileHeld { layer: layer(*id) },
        Action::LayerSwitch { layer: id } => Message::ActionLayerSwitch { layer: layer(*id) },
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
