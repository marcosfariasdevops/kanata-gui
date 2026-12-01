//! The preset model: what the app stores for an app preset (ADR 0004) and generates a .kbd from.
//!
//! A preset names a physical layout and holds an ordered list of layers, the first being the base
//! layer. Each layer maps evdev codes to actions; a key with no entry is passthrough. The model
//! serialises to JSON with a top-level integer `schema`; reading older or newer versions is the
//! store's job (#52), this module only holds the field and the current number.
//!
//! Every type here refuses unknown fields, so a file written by a newer app fails to load instead
//! of silently losing data. Adding a field to the file format therefore bumps [`SCHEMA`], with a
//! migration in #52.

use crate::layout::LayoutId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The schema version `Preset::new` writes.
pub const SCHEMA: u32 = 1;

/// A layer's identity: stable across renames, so actions that point at a layer survive one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LayerId(pub u32);

/// A modifier key held together with another key, in kanata's left/right spelling.
///
/// The variants are in the order the generator writes them, so a set of modifiers always gives
/// the same prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    /// `C-`
    LeftCtrl,
    /// `RC-`
    RightCtrl,
    /// `S-`
    LeftShift,
    /// `RS-`
    RightShift,
    /// `A-`
    LeftAlt,
    /// `RA-` (also `AG-`): `AltGr` on most layouts.
    RightAlt,
    /// `M-`
    LeftMeta,
    /// `RM-`
    RightMeta,
}

impl Modifier {
    /// The prefix kanata's parser reads (parser/src/cfg/mod.rs, `KEYMODI`).
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Modifier::LeftCtrl => "C-",
            Modifier::RightCtrl => "RC-",
            Modifier::LeftShift => "S-",
            Modifier::RightShift => "RS-",
            Modifier::LeftAlt => "A-",
            Modifier::RightAlt => "RA-",
            Modifier::LeftMeta => "M-",
            Modifier::RightMeta => "RM-",
        }
    }
}

/// What a physical key does on a layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// The key means the same as on the base layer, on every layer. The generated file writes the
    /// key's own name on the base layer and `_` elsewhere, and its `defcfg` has
    /// `delegate-to-first-layer yes`, so a layer reached by `layer-switch` falls back to the base
    /// layer's action and not to the bare key.
    Passthrough,
    /// Another key, by evdev code.
    Key { code: u16 },
    /// Another key with modifiers held, by evdev code.
    KeyWithMods { mods: BTreeSet<Modifier>, code: u16 },
    /// The key does nothing (`XX`).
    NoOp,
    /// A layer active while the key is held (`layer-while-held`).
    LayerWhileHeld { layer: LayerId },
    /// Switch to a layer until another switch (`layer-switch`).
    LayerSwitch { layer: LayerId },
}

/// One layer: a name to show, and the actions of the keys that are not passthrough.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: LayerId,
    /// Shown to the user; the generator derives the kanata identifier from it.
    pub name: String,
    /// Keyed by evdev code. A key with no entry is passthrough.
    pub keys: BTreeMap<u16, Action>,
}

/// An app preset.
///
/// The model has no user-facing `defcfg` options yet; the generated file has a fixed `defcfg`
/// (`kbd::DEFCFG`). Device options come with later issues.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// The schema version of this file, ADR 0004.
    pub schema: u32,
    pub layout: LayoutId,
    /// The first layer is the base layer.
    pub layers: Vec<Layer>,
}

impl Preset {
    /// A preset at the current schema with a single empty base layer named `base`.
    #[must_use]
    pub fn new(layout: LayoutId) -> Preset {
        Preset {
            schema: SCHEMA,
            layout,
            layers: vec![Layer {
                id: LayerId(0),
                name: "base".to_owned(),
                keys: BTreeMap::new(),
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_has_the_schema_and_round_trips() {
        let mut p = Preset::new(LayoutId::Iso);
        p.layers[0].keys.insert(
            30,
            Action::KeyWithMods {
                mods: [Modifier::RightAlt, Modifier::LeftCtrl].into(),
                code: 31,
            },
        );
        p.layers[0]
            .keys
            .insert(31, Action::LayerSwitch { layer: LayerId(0) });
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.starts_with(r#"{"schema":1,"layout":"iso","#), "{json}");
        assert!(json.contains(r#""type":"key_with_mods""#), "{json}");
        assert_eq!(serde_json::from_str::<Preset>(&json).unwrap(), p);
    }

    #[test]
    fn unknown_fields_are_refused() {
        let json = serde_json::to_string(&Preset::new(LayoutId::Ansi)).unwrap();
        let extra = json.replacen('{', r#"{"future":1,"#, 1);
        assert!(serde_json::from_str::<Preset>(&extra).is_err());
        let layer = json.replacen(r#""id":0"#, r#""id":0,"future":1"#, 1);
        assert!(serde_json::from_str::<Preset>(&layer).is_err());
        // serde cannot refuse extra fields on the unit variants of a tagged enum, only on the others.
        let action = r#"{"type":"key","code":1,"future":1}"#;
        assert!(serde_json::from_str::<Action>(action).is_err());
    }
}
