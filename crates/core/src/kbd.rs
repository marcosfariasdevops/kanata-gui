//! Generates the .kbd text kanata runs from a preset (ADR 0004: the app writes it, never reads it
//! back).
//!
//! What the file holds:
//! - A header saying it is generated, with no timestamp, so the same preset gives the same bytes.
//! - A `defcfg`, [`DEFCFG`]: `process-unmapped-keys no` and `delegate-to-first-layer yes`; [`DEFCFG_PRESS`], with
//!   `process-unmapped-keys yes`, when the preset's setting says so or a key is a `tap-hold-press` or
//!   `tap-hold-release`, which decide on other keys' presses and releases and see only the keys kanata processes (#33).
//!   With keyboards to leave alone (#31) it also has `linux-dev-names-exclude`, a list of quoted names ([`defcfg`],
//!   [`crate::devices::config_atom`]), and the other options of #48 after it ([`defcfg_with`],
//!   [`crate::defcfg_options`]). The generator never writes `danger-enable-cmd` or
//!   `danger-tcp-allow-keylogging`. The TCP port is not a config option; kanata takes it on the
//!   command line only (ADR 0003).
//! - `defsrc` lists every key of the layout in row-major order, one text row per keyboard row.
//!   Because every key of the layout is in `defsrc`, `process-unmapped-keys` is `no`: it only
//!   affects keys outside `defsrc`, which then pass through untouched.
//! - One `deflayer` per layer. Passthrough means "the same as the base layer" on every other
//!   layer, including one reached by `layer-switch`: the base layer writes the key's own name,
//!   every other layer writes `_` (transparent), and `delegate-to-first-layer yes` makes a
//!   transparent key fall to the first (base) layer instead of to `defsrc` (kanata's default for a
//!   `layer-switch` layer, which would lose the base layer's remaps).
//!   Cells are separated by one space, so a change to one key changes one line.
//! - Layer names are sanitised, see [`sanitize_layer_name`] and [`layer_names`].

use crate::defcfg_options::DefcfgOptions;
use crate::devices;
use crate::instance::InstanceId;
use crate::keys;
use crate::layout::Layout;
use crate::preset::{
    Action, CAPS_WORD_TIMEOUT, CHORDS_MIN_IDLE, Hold, LayerId, MacroStep, MouseDirection, Preset,
    SCHEMA, SEQUENCE_TIMEOUT, SequenceInputMode, TAP_DANCE_TIMEOUT, TapHoldVariant, dance_fits,
    macro_fits, mouse_distance_fits, unicode_char,
};
use crate::settings::Claim;
use std::collections::{BTreeSet, HashMap};
use std::fmt::{self, Write as _};

/// The `defcfg` every generated file starts with. `process-unmapped-keys no` because `defsrc` holds
/// every key of the layout (see the module note) and it also silences kanata's "no defcfg" warning;
/// `delegate-to-first-layer yes` gives passthrough its meaning on `layer-switch` layers.
pub const DEFCFG: &str = "(defcfg\n  process-unmapped-keys no\n  delegate-to-first-layer yes\n)\n";

/// The `defcfg` of a config with a `tap-hold-press` or a `tap-hold-release`: [`DEFCFG`] with `process-unmapped-keys yes`,
/// because those two decide on other keys' presses and releases and kanata only sees the keys it processes. A plain
/// `tap-hold` decides by time alone, so a config with only those keeps [`DEFCFG`] and the same bytes it had before.
pub const DEFCFG_PRESS: &str =
    "(defcfg\n  process-unmapped-keys yes\n  delegate-to-first-layer yes\n)\n";

/// What [`is_generated`] looks for: the start of both `defcfg`s up to the value of `process-unmapped-keys`, and what
/// follows it, since the options after that vary.
const DEFCFG_HEAD: &str = "(defcfg\n  process-unmapped-keys ";
const DEFCFG_NEXT: &str = "\n  delegate-to-first-layer yes\n";

/// Whether `text` is a config this generator wrote: it holds the start of its `defcfg`.
#[must_use]
pub fn is_generated(text: &str) -> bool {
    ["no", "yes"]
        .iter()
        .any(|value| text.contains(&format!("{DEFCFG_HEAD}{value}{DEFCFG_NEXT}")))
}

/// The `defcfg` of a preset's config: [`DEFCFG`] or [`DEFCFG_PRESS`] by `process_unmapped_keys`, and the keyboards
/// `excluded` as `linux-dev-names-exclude` after them, which kanata reads only when it starts (ADR 0003).
///
/// # Errors
/// [`GenerateError::UnwritableDevice`] for a name that a config cannot hold ([`crate::devices::writable`]).
pub fn defcfg(
    process_unmapped_keys: bool,
    excluded: &BTreeSet<String>,
) -> Result<String, GenerateError> {
    defcfg_with(process_unmapped_keys, excluded, &DefcfgOptions::default())
}

/// [`defcfg`] with the preset's other options (#48) after the keyboards: the named ones, then the raw list.
///
/// # Errors
/// [`GenerateError::UnwritableDevice`] as [`defcfg`], and [`GenerateError::DefcfgOption`] for a raw option that
/// [`DefcfgOptions::check`] refuses (a preset file can be edited by hand).
pub fn defcfg_with(
    process_unmapped_keys: bool,
    excluded: &BTreeSet<String>,
    options: &DefcfgOptions,
) -> Result<String, GenerateError> {
    let mut atoms = Vec::new();
    for name in excluded {
        atoms.push(
            devices::config_atom(name)
                .ok_or_else(|| GenerateError::UnwritableDevice(name.clone()))?,
        );
    }
    let base = if process_unmapped_keys {
        DEFCFG_PRESS
    } else {
        DEFCFG
    };
    let mut lines = Vec::new();
    if !atoms.is_empty() {
        lines.push(format!("linux-dev-names-exclude ({})", atoms.join(" ")));
    }
    lines.extend(options.lines().map_err(GenerateError::DefcfgOption)?);
    if lines.is_empty() {
        return Ok(base.to_owned());
    }
    let mut out = base.strip_suffix(")\n").unwrap_or(base).to_owned();
    for line in &lines {
        out.push_str("  ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(")\n");
    Ok(out)
}

/// Why a preset cannot be turned into a config.
#[derive(Debug, PartialEq, Eq)]
pub enum GenerateError {
    /// The preset's `schema` is not the one this generator writes (`preset::SCHEMA`); the store
    /// migrates before generating.
    SchemaMismatch { found: u32 },
    /// The preset has no layers.
    NoLayers,
    /// Two layers share this id.
    DuplicateLayerId(LayerId),
    /// An action points at a layer id no layer has.
    UnknownLayer(LayerId),
    /// A layer has an action for a code the physical layout has no key for.
    KeyNotInLayout { layer: LayerId, code: u16 },
    /// A keyboard to leave alone has a name that a config cannot hold ([`crate::devices::writable`]).
    UnwritableDevice(String),
    /// A raw `defcfg` option that is refused (#48, [`crate::defcfg_options::RawError`]).
    DefcfgOption(crate::defcfg_options::RawError),
    /// An action uses a code with no kanata name.
    UnnamedKey(u16),
    /// A tap-hold's hold timeout is 0, its own or the preset's, which kanata does not take.
    InvalidTimeout { layer: LayerId, code: u16 },
    /// A macro has no step, more than [`crate::preset::MACRO_MAX_STEPS`], or a delay outside 1 to
    /// [`crate::preset::MACRO_MAX_DELAY_MS`] ms.
    InvalidMacro { layer: LayerId, code: u16 },
    /// A one-shot's timeout is 0, its own or the preset's (#34).
    InvalidOneShotTimeout { layer: LayerId, code: u16 },
    /// A tap-dance has fewer than [`crate::preset::TAP_DANCE_MIN_STEPS`] steps, more than
    /// [`crate::preset::TAP_DANCE_MAX_STEPS`], a delay among them, or a timeout of 0 (#71).
    InvalidTapDance { layer: LayerId, code: u16 },
    /// A caps-word's timeout is 0 (#71).
    InvalidCapsWordTimeout { layer: LayerId, code: u16 },
    /// A Unicode action holds a codepoint that is not a character a key may type ([`crate::preset::unicode_char`], #41).
    InvalidUnicode { layer: LayerId, code: u16 },
    /// A mouse wheel or pointer action has an interval of 0 or a distance outside 1 to
    /// [`crate::preset::MOUSE_MAX_DISTANCE`], its own or the preset's (#42).
    InvalidMouse { layer: LayerId, code: u16 },
    /// The chord at this place of the list has too few or too many keys, a key the layout does not have, a timeout of 0,
    /// passthrough as its action, an action that is invalid, or the keys of an earlier chord (#43).
    InvalidChord { chord: usize },
    /// The preset's `chords-v2-min-idle` is below [`CHORDS_MIN_IDLE`], which kanata does not take (#43).
    InvalidChordsIdle,
    /// The leader sequence at this place of the list has no key or too many, passthrough or the leader as its action, an
    /// invalid action, or keys that start, or are the start of, an earlier sequence's (#70).
    InvalidSequence { sequence: usize },
    /// The preset's `sequence-timeout` is 0, which kanata does not take (#70).
    InvalidSequenceTimeout,
    /// The config is for a keyboard's instance whose claim is gone (ADR 0029): it would read no keyboard of its own.
    Unclaimed,
    /// The generated config has no `defcfg` to write an instance's device options into.
    NoDefcfg,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenerateError::SchemaMismatch { found } => {
                write!(f, "the preset has schema {found}, expected {SCHEMA}")
            }
            GenerateError::NoLayers => write!(f, "the preset has no layers"),
            GenerateError::Unclaimed => write!(f, "the keyboard's instance has no claim"),
            GenerateError::NoDefcfg => write!(f, "the config has no defcfg"),
            GenerateError::DuplicateLayerId(id) => write!(f, "two layers have the id {}", id.0),
            GenerateError::UnknownLayer(id) => {
                write!(
                    f,
                    "an action points at layer {}, which does not exist",
                    id.0
                )
            }
            GenerateError::KeyNotInLayout { layer, code } => {
                write!(
                    f,
                    "layer {} maps key {code}, which the layout does not have",
                    layer.0
                )
            }
            GenerateError::UnnamedKey(code) => write!(f, "key {code} has no kanata name"),
            GenerateError::UnwritableDevice(name) => write!(
                f,
                "the keyboard {name:?} to leave alone has a name a config cannot hold"
            ),
            GenerateError::DefcfgOption(e) => write!(f, "{e}"),
            GenerateError::InvalidTimeout { layer, code } => write!(
                f,
                "the tap-hold on key {code} of layer {} has a hold timeout of 0",
                layer.0
            ),
            GenerateError::InvalidMacro { layer, code } => write!(
                f,
                "the macro on key {code} of layer {} has no steps, too many, or a delay out of range",
                layer.0
            ),
            GenerateError::InvalidOneShotTimeout { layer, code } => write!(
                f,
                "the one-shot on key {code} of layer {} has a timeout of 0",
                layer.0
            ),
            GenerateError::InvalidTapDance { layer, code } => write!(
                f,
                "the tap-dance on key {code} of layer {} has too few or too many steps, a delay, or a timeout of 0",
                layer.0
            ),
            GenerateError::InvalidCapsWordTimeout { layer, code } => write!(
                f,
                "the caps-word on key {code} of layer {} has a timeout of 0",
                layer.0
            ),
            GenerateError::InvalidUnicode { layer, code } => write!(
                f,
                "the Unicode action on key {code} of layer {} holds a codepoint that cannot be typed",
                layer.0
            ),
            GenerateError::InvalidMouse { layer, code } => write!(
                f,
                "the mouse action on key {code} of layer {} has an interval of 0 or a distance out of range",
                layer.0
            ),
            GenerateError::InvalidChord { chord } => write!(
                f,
                "chord {} has too few or too many keys, a key out of the layout, a timeout of 0, an invalid action, or the keys of another chord",
                chord + 1
            ),
            GenerateError::InvalidChordsIdle => {
                write!(f, "the chords' idle time is below {CHORDS_MIN_IDLE} ms")
            }
            GenerateError::InvalidSequence { sequence } => write!(
                f,
                "leader sequence {} has no keys or too many, an invalid action, or keys that clash with another sequence",
                sequence + 1
            ),
            GenerateError::InvalidSequenceTimeout => {
                write!(f, "the leader sequences' timeout is 0")
            }
        }
    }
}

impl std::error::Error for GenerateError {}

impl GenerateError {
    /// The error of an action's text, which does not know where the action is, with the layer and the key.
    fn at(self, layer: LayerId, code: u16) -> Self {
        match self {
            GenerateError::InvalidTimeout { .. } => GenerateError::InvalidTimeout { layer, code },
            GenerateError::InvalidOneShotTimeout { .. } => {
                GenerateError::InvalidOneShotTimeout { layer, code }
            }
            GenerateError::InvalidMacro { .. } => GenerateError::InvalidMacro { layer, code },
            GenerateError::InvalidTapDance { .. } => GenerateError::InvalidTapDance { layer, code },
            GenerateError::InvalidCapsWordTimeout { .. } => {
                GenerateError::InvalidCapsWordTimeout { layer, code }
            }
            GenerateError::InvalidUnicode { .. } => GenerateError::InvalidUnicode { layer, code },
            GenerateError::InvalidMouse { .. } => GenerateError::InvalidMouse { layer, code },
            other => other,
        }
    }
}

/// A kanata layer identifier made from a display name: ASCII lower-case letters and digits, with
/// every other run of characters turned into one `-`, no leading or trailing `-`; `layer` when
/// nothing is left. It is always safe as an atom: no whitespace, parentheses, quotes, `$`, `;`
/// or non-ASCII. It does not make names unique; [`layer_names`] does.
#[must_use]
pub fn sanitize_layer_name(name: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(c.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if out.is_empty() {
        "layer".to_owned()
    } else {
        out
    }
}

/// The kanata identifier of each layer of the preset, in layer order: the sanitised display
/// names, made unique by appending `-2`, `-3`, ... to a later layer whose name is taken.
#[must_use]
pub fn layer_names(preset: &Preset) -> Vec<String> {
    let mut used = BTreeSet::new();
    preset
        .layers
        .iter()
        .map(|layer| {
            let stem = sanitize_layer_name(&layer.name);
            let mut candidate = stem.clone();
            let mut n = 2;
            while !used.insert(candidate.clone()) {
                candidate = format!("{stem}-{n}");
                n += 1;
            }
            candidate
        })
        .collect()
}

/// The layer whose kanata identifier is `name` ([`layer_names`]): how a layer kanata reports maps back to the preset's.
#[must_use]
pub fn layer_by_name(preset: &Preset, name: &str) -> Option<LayerId> {
    layer_names(preset)
        .iter()
        .position(|candidate| candidate == name)
        .map(|at| preset.layers[at].id)
}

/// Which keyboards an instance's kanata reads ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md), "Devices"): the
/// device options the generator adds to a preset's `defcfg` for the instance that runs it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Devices {
    /// No keyboard is claimed: the preset's own `defcfg`, as it was before ADR 0029.
    #[default]
    Alone,
    /// The default instance while keyboards are claimed: the preset's keyboards to leave alone and every claimed name are
    /// excluded, and kanata runs on with no keyboard left to read.
    Default { claimed: BTreeSet<String> },
    /// A claimed keyboard's instance: only the keyboard of that name is read, the preset's keyboards to leave alone do not
    /// apply, and kanata runs on while the keyboard is unplugged.
    Keyboard { name: String },
    /// A keyboard's instance whose claim is gone: no config is generated for it ([`GenerateError::Unclaimed`]).
    Unclaimed,
}

impl Devices {
    /// The devices of `instance` given the claims.
    #[must_use]
    pub fn of(instance: InstanceId, claims: &[Claim]) -> Self {
        match instance {
            InstanceId::Default if claims.is_empty() => Self::Alone,
            InstanceId::Default => Self::Default {
                claimed: claims.iter().map(|c| c.name.clone()).collect(),
            },
            InstanceId::Keyboard(_) => claims
                .iter()
                .find(|c| c.id() == instance)
                // an instance whose claim is gone has no name to read; the session releases it
                .map_or(Self::Unclaimed, |c| Self::Keyboard {
                    name: c.name.clone(),
                }),
        }
    }

    /// Whether a keyboard is claimed: then only an app preset can run, since the app writes the device options into its
    /// `defcfg` and cannot into a text preset's (ADR 0029).
    #[must_use]
    pub const fn claims(&self) -> bool {
        !matches!(self, Self::Alone)
    }
}

/// What the generator writes for `linux-continue-if-no-devs-found`.
const CONTINUE: &str = "  linux-continue-if-no-devs-found";

/// `text`, a generated config, with `extra` lines and `linux-continue-if-no-devs-found yes` at the end of its `defcfg`,
/// in place of the preset's own value of that option.
fn with_device_lines(text: &str, extra: &[String]) -> Result<String, GenerateError> {
    let (head, rest) = text
        .split_once("(defcfg\n")
        .ok_or(GenerateError::NoDefcfg)?;
    let (body, tail) = rest.split_once("\n)\n").ok_or(GenerateError::NoDefcfg)?;
    let mut out = String::with_capacity(text.len() + 128);
    out.push_str(head);
    out.push_str("(defcfg\n");
    for line in body.lines().filter(|line| !line.starts_with(CONTINUE)) {
        out.push_str(line);
        out.push('\n');
    }
    for line in extra {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(CONTINUE);
    out.push_str(" yes\n)\n");
    out.push_str(tail);
    Ok(out)
}

/// Generates the config of `preset` for an instance that reads `devices` (ADR 0029). [`Devices::Alone`] is [`generate`].
///
/// # Errors
/// See [`GenerateError`]; a claimed name a config cannot hold is [`GenerateError::UnwritableDevice`].
pub fn generate_for(preset: &Preset, devices: &Devices) -> Result<String, GenerateError> {
    match devices {
        Devices::Alone => generate(preset),
        Devices::Default { claimed } => {
            let mut preset = preset.clone();
            preset.excluded_devices.extend(claimed.iter().cloned());
            with_device_lines(&generate(&preset)?, &[])
        }
        Devices::Keyboard { name } => {
            let atom = devices::config_atom(name)
                .ok_or_else(|| GenerateError::UnwritableDevice(name.clone()))?;
            let mut preset = preset.clone();
            preset.excluded_devices.clear();
            with_device_lines(
                &generate(&preset)?,
                &[format!("  linux-dev-names-include ({atom})")],
            )
        }
        Devices::Unclaimed => Err(GenerateError::Unclaimed),
    }
}

/// Generates the .kbd text for a preset on its physical layout ([`Preset::geometry`]).
///
/// # Errors
/// See [`GenerateError`].
pub fn generate(preset: &Preset) -> Result<String, GenerateError> {
    generate_on(preset, &preset.geometry())
}

/// Like [`generate`], on a given layout; `preset.layout` is ignored.
///
/// # Errors
/// See [`GenerateError`].
pub fn generate_on(preset: &Preset, layout: &Layout) -> Result<String, GenerateError> {
    if preset.schema != SCHEMA {
        return Err(GenerateError::SchemaMismatch {
            found: preset.schema,
        });
    }
    if preset.layers.is_empty() {
        return Err(GenerateError::NoLayers);
    }
    let names = layer_names(preset);
    let mut by_id: HashMap<LayerId, &str> = HashMap::new();
    for (layer, name) in preset.layers.iter().zip(&names) {
        if by_id.insert(layer.id, name).is_some() {
            return Err(GenerateError::DuplicateLayerId(layer.id));
        }
    }

    // One column per layout key; one list of cells (defsrc first) per layer.
    let mut src = Vec::new();
    for key in &layout.keys {
        src.push(
            key.kanata_name()
                .ok_or(GenerateError::UnnamedKey(key.code))?
                .to_owned(),
        );
    }
    let mut columns = vec![src];
    for (n, layer) in preset.layers.iter().enumerate() {
        if let Some(&code) = layer
            .keys
            .keys()
            .find(|c| layout.keys.iter().all(|k| k.code != **c))
        {
            return Err(GenerateError::KeyNotInLayout {
                layer: layer.id,
                code,
            });
        }
        let mut cells = Vec::new();
        for key in &layout.keys {
            let cell = match layer.keys.get(&key.code) {
                None | Some(Action::Passthrough) if n > 0 => "_".to_owned(),
                None | Some(Action::Passthrough) => key
                    .kanata_name()
                    .ok_or(GenerateError::UnnamedKey(key.code))?
                    .to_owned(),
                Some(action) => {
                    action_text(action, &by_id, preset).map_err(|e| e.at(layer.id, key.code))?
                }
            };
            cells.push(cell);
        }
        columns.push(cells);
    }

    // Keys sharing a y are one text row; cells are separated by one space.
    let mut row_ends = Vec::new();
    for (i, key) in layout.keys.iter().enumerate() {
        if layout
            .keys
            .get(i + 1)
            .is_none_or(|next| next.y.to_bits() != key.y.to_bits())
        {
            row_ends.push(i + 1);
        }
    }
    let block = |cells: &[String]| {
        let mut text = String::new();
        let mut start = 0;
        for &end in &row_ends {
            text.push_str("  ");
            text.push_str(&cells[start..end].join(" "));
            text.push('\n');
            start = end;
        }
        text
    };

    let mut out = String::from(
        ";; generated by kanata-gui, do not edit.\n\
         ;; Change the preset in kanata-gui; this file is overwritten on every apply.\n\n",
    );
    out.push_str(&preset_defcfg(preset)?);
    if preset.needs_hands() {
        out.push('\n');
        out.push_str(&defhands(layout));
    }
    out.push_str("\n(defsrc\n");
    out.push_str(&block(&columns[0]));
    out.push_str(")\n");
    for (name, cells) in names.iter().zip(&columns[1..]) {
        out.push_str("\n(deflayer ");
        out.push_str(name);
        out.push('\n');
        out.push_str(&block(cells));
        out.push_str(")\n");
    }
    out.push_str(&chords_text(preset, layout, &by_id)?);
    out.push_str(&sequences_text(preset, &by_id)?);
    Ok(out)
}

fn preset_defcfg(preset: &Preset) -> Result<String, GenerateError> {
    Ok(with_lines(
        defcfg_with(
            preset.processes_unmapped_keys(),
            &preset.excluded_devices,
            &preset.defcfg,
        )?,
        &extra_options(preset)?,
    ))
}

/// The `defcfg` lines the chords need (#43): `concurrent-tap-hold yes`, which kanata requires of `defchordsv2`, and the
/// idle time when it is not kanata's own, none without a chord; then the leader sequences' timeout and input mode (#70)
/// where they are not kanata's own.
fn extra_options(preset: &Preset) -> Result<Vec<String>, GenerateError> {
    let mut lines = Vec::new();
    if !preset.chords.is_empty() {
        if preset.chords_min_idle < CHORDS_MIN_IDLE {
            return Err(GenerateError::InvalidChordsIdle);
        }
        lines.push("concurrent-tap-hold yes".to_owned());
        if preset.chords_min_idle != CHORDS_MIN_IDLE {
            lines.push(format!("chords-v2-min-idle {}", preset.chords_min_idle));
        }
    }
    if preset.sequence_timeout == 0 {
        return Err(GenerateError::InvalidSequenceTimeout);
    }
    if preset.sequence_timeout != SEQUENCE_TIMEOUT {
        lines.push(format!("sequence-timeout {}", preset.sequence_timeout));
    }
    if preset.sequence_input_mode != SequenceInputMode::default() {
        lines.push(format!(
            "sequence-input-mode {}",
            preset.sequence_input_mode.kanata_name()
        ));
    }
    Ok(lines)
}

/// The leader sequences (#70): a virtual key of each one's action (`defvirtualkeys`, named `seq-1` on), and the
/// sequences that press them (`defseq`), after a blank line; nothing without a sequence.
fn sequences_text(
    preset: &Preset,
    layers: &HashMap<LayerId, &str>,
) -> Result<String, GenerateError> {
    if preset.sequences.is_empty() {
        return Ok(String::new());
    }
    let mut keys_out = String::from("\n(defvirtualkeys\n");
    let mut seqs_out = String::from("\n(defseq\n");
    for (n, sequence) in preset.sequences.iter().enumerate() {
        if !sequence.fits()
            || preset.sequences[..n]
                .iter()
                .any(|earlier| earlier.conflicts(sequence))
        {
            return Err(GenerateError::InvalidSequence { sequence: n });
        }
        let action = action_text(&sequence.action, layers, preset).map_err(|e| match e {
            GenerateError::UnknownLayer(_) | GenerateError::UnnamedKey(_) => e,
            _ => GenerateError::InvalidSequence { sequence: n },
        })?;
        let names = sequence
            .keys
            .iter()
            .map(|&code| sequence_key(code))
            .collect::<Result<Vec<_>, _>>()?;
        let name = format!("seq-{}", n + 1);
        let _ = writeln!(keys_out, "  {name} {action}");
        let _ = writeln!(seqs_out, "  {name} ({})", names.join(" "));
    }
    keys_out.push_str(")\n");
    seqs_out.push_str(")\n");
    Ok(keys_out + &seqs_out)
}

/// A key of a leader sequence as `defseq` names it: kanata reads the list as a macro's, where a bare digit would be a
/// number, so the digit keys go by their other name.
fn sequence_key(code: u16) -> Result<String, GenerateError> {
    keys::kanata_name(code)
        .map(|name| match name.as_bytes() {
            [digit] if digit.is_ascii_digit() => format!("Digit{name}"),
            _ => name.to_owned(),
        })
        .ok_or(GenerateError::UnnamedKey(code))
}

/// A `defcfg` with `lines` added at its end.
fn with_lines(defcfg: String, lines: &[String]) -> String {
    if lines.is_empty() {
        return defcfg;
    }
    let mut out = defcfg.strip_suffix(")\n").unwrap_or(&defcfg).to_owned();
    for line in lines {
        out.push_str("  ");
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(")\n");
    out
}

/// The `defchordsv2` of the preset's chords (#43), after a blank line; nothing without a chord. Each chord is its keys,
/// its action, its timeout, its release behaviour and the layers it is off on.
fn chords_text(
    preset: &Preset,
    layout: &Layout,
    layers: &HashMap<LayerId, &str>,
) -> Result<String, GenerateError> {
    if preset.chords.is_empty() {
        return Ok(String::new());
    }
    let mut seen = BTreeSet::new();
    let mut out = String::from("\n(defchordsv2\n");
    for (n, chord) in preset.chords.iter().enumerate() {
        let invalid = GenerateError::InvalidChord { chord: n };
        if !chord.fits()
            || !seen.insert(&chord.keys)
            || chord
                .keys
                .iter()
                .any(|code| layout.keys.iter().all(|key| key.code != *code))
        {
            return Err(invalid);
        }
        let names = chord
            .keys
            .iter()
            .map(|&code| keys::kanata_name(code).ok_or(GenerateError::UnnamedKey(code)))
            .collect::<Result<Vec<_>, _>>()?;
        let action = action_text(&chord.action, layers, preset).map_err(|e| match e {
            GenerateError::UnknownLayer(_) | GenerateError::UnnamedKey(_) => e,
            _ => GenerateError::InvalidChord { chord: n },
        })?;
        let off = chord
            .disabled_layers
            .iter()
            .map(|id| {
                layers
                    .get(id)
                    .copied()
                    .ok_or(GenerateError::UnknownLayer(*id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let _ = writeln!(
            out,
            "  ({}) {action} {} {} ({})",
            names.join(" "),
            chord.timeout,
            chord.release.kanata_name(),
            off.join(" ")
        );
    }
    out.push_str(")\n");
    Ok(out)
}

fn action_text(
    action: &Action,
    layers: &HashMap<LayerId, &str>,
    preset: &Preset,
) -> Result<String, GenerateError> {
    let layer = |id: &LayerId| {
        layers
            .get(id)
            .copied()
            .ok_or(GenerateError::UnknownLayer(*id))
    };
    let key = |code: u16| keys::kanata_name(code).ok_or(GenerateError::UnnamedKey(code));
    let timings = preset.tap_hold;
    Ok(match action {
        // The caller handles passthrough: it depends on the layer's position.
        Action::Passthrough => "_".to_owned(),
        Action::Key { code } => key(*code)?.to_owned(),
        Action::KeyWithMods { mods, code } => {
            let prefix: String = mods.iter().map(|m| m.prefix()).collect();
            format!("{prefix}{}", key(*code)?)
        }
        Action::NoOp => "XX".to_owned(),
        Action::LayerWhileHeld { layer: id } => format!("(layer-while-held {})", layer(id)?),
        Action::LayerSwitch { layer: id } => format!("(layer-switch {})", layer(id)?),
        Action::Macro { steps } => macro_text(steps)?,
        Action::TapHold {
            variant,
            tap,
            hold,
            tap_timeout,
            hold_timeout,
            prior_idle,
        } => tap_hold_text(
            *variant,
            *tap,
            &hold_text(*hold, layers)?,
            (
                tap_timeout.unwrap_or(timings.tap_timeout),
                hold_timeout.unwrap_or(timings.hold_timeout),
            ),
            *prior_idle,
        )?,
        Action::TapDance { steps, timeout } => tap_dance_text(steps, *timeout)?,
        Action::CapsWord { toggle, timeout } => caps_word_text(*toggle, *timeout)?,
        Action::Leader => "sldr".to_owned(),
        Action::OneShot { effect, timeout } => {
            let effect = hold_text(*effect, layers)?;
            let timeout = timeout.unwrap_or(preset.one_shot_timeout);
            if timeout == 0 {
                // the caller says where
                return Err(GenerateError::InvalidOneShotTimeout {
                    layer: LayerId(0),
                    code: 0,
                });
            }
            format!("(one-shot-press {timeout} {effect})")
        }
        Action::Unicode { codepoint } => {
            if unicode_char(*codepoint).is_none() {
                // the caller says where
                return Err(GenerateError::InvalidUnicode {
                    layer: LayerId(0),
                    code: 0,
                });
            }
            // the hex form, which kanata reads whatever the character is (a space, a parenthesis, a quote)
            format!("(unicode U+{codepoint:04X})")
        }
        Action::MouseButton { button } => button.kanata_name().to_owned(),
        Action::MouseWheel {
            direction,
            interval,
            distance,
        } => mouse_text(
            "mwheel",
            *direction,
            interval.unwrap_or(preset.mouse.wheel_interval),
            distance.unwrap_or(preset.mouse.wheel_distance),
        )?,
        Action::MouseMove {
            direction,
            interval,
            distance,
        } => mouse_text(
            "movemouse",
            *direction,
            interval.unwrap_or(preset.mouse.move_interval),
            distance.unwrap_or(preset.mouse.move_distance),
        )?,
    })
}

/// What a tap-hold holds, or a one-shot applies, as an action: a modifier's key or a layer held.
fn hold_text(hold: Hold, layers: &HashMap<LayerId, &str>) -> Result<String, GenerateError> {
    Ok(match hold {
        Hold::Modifier { modifier } => modifier.key_name().to_owned(),
        Hold::Layer { layer: id } => format!(
            "(layer-while-held {})",
            layers.get(&id).ok_or(GenerateError::UnknownLayer(id))?
        ),
    })
}

/// A tap-hold of `variant`: `hold` is its hold action and `timeouts` its tap repeat and hold timeouts.
fn tap_hold_text(
    variant: TapHoldVariant,
    tap: u16,
    hold: &str,
    (tap_timeout, hold_timeout): (u16, u16),
    prior_idle: Option<u16>,
) -> Result<String, GenerateError> {
    if hold_timeout == 0 {
        // the caller says where
        return Err(GenerateError::InvalidTimeout {
            layer: LayerId(0),
            code: tap,
        });
    }
    let tap_key = keys::kanata_name(tap).ok_or(GenerateError::UnnamedKey(tap))?;
    let idle = prior_idle.map_or_else(String::new, |ms| format!(" (require-prior-idle {ms})"));
    let name = variant.kanata_name();
    Ok(if variant.needs_hands() {
        // the opposite-hand variants take the hold timeout as their one number and the tap repeat as an option
        // (kanata's default for it is 0, as when it is left out)
        let repress = if tap_timeout == 0 {
            String::new()
        } else {
            format!(" (tap-repress-timeout {tap_timeout})")
        };
        format!("({name} {hold_timeout} {tap_key} {hold}{repress}{idle})")
    } else {
        format!("({name} {tap_timeout} {hold_timeout} {tap_key} {hold}{idle})")
    })
}

/// A tap-dance of `steps`, one key or key with modifiers for each count of taps.
fn tap_dance_text(steps: &[MacroStep], timeout: Option<u16>) -> Result<String, GenerateError> {
    let refused = GenerateError::InvalidTapDance {
        layer: LayerId(0),
        code: 0,
    };
    let timeout = timeout.unwrap_or(TAP_DANCE_TIMEOUT);
    if timeout == 0 || !dance_fits(steps) {
        // the caller says where
        return Err(refused);
    }
    let mut words = Vec::with_capacity(steps.len());
    for step in steps {
        let (mods, code) = match step {
            MacroStep::Key { code } => (None, *code),
            MacroStep::KeyWithMods { mods, code } => (Some(mods), *code),
            // `dance_fits` has refused a delay
            MacroStep::Delay { .. } => return Err(refused),
        };
        let name = keys::kanata_name(code).ok_or(GenerateError::UnnamedKey(code))?;
        let prefix: String = mods.map_or_else(String::new, |mods| {
            mods.iter().map(|m| m.prefix()).collect()
        });
        words.push(format!("{prefix}{name}"));
    }
    Ok(format!("(tap-dance {timeout} ({}))", words.join(" ")))
}

/// A caps-word, or with `toggle` one that a second press ends.
fn caps_word_text(toggle: bool, timeout: Option<u16>) -> Result<String, GenerateError> {
    let timeout = timeout.unwrap_or(CAPS_WORD_TIMEOUT);
    if timeout == 0 {
        // the caller says where
        return Err(GenerateError::InvalidCapsWordTimeout {
            layer: LayerId(0),
            code: 0,
        });
    }
    let name = if toggle {
        "caps-word-toggle"
    } else {
        "caps-word"
    };
    Ok(format!("({name} {timeout})"))
}

/// The `defhands` of a layout (#68): the keys left of the line between G and H, as touch typing splits them, are the left
/// hand's, the keys right of it the right hand's. A key across the line (the space bar) belongs to neither, so
/// kanata ignores it while a tap-hold waits. Without a G and an H on the layout, the line is its middle. Only the layout
/// decides, so the same layout always gives the same text.
fn defhands(layout: &Layout) -> String {
    const KEY_G: u16 = 34;
    const KEY_H: u16 = 35;
    // keys that touch the line are the side they sit on, not across it
    const EPS: f32 = 1e-3;
    let centre = |code: u16| {
        layout
            .keys
            .iter()
            .find(|key| key.code == code)
            .map(|key| key.x + key.w / 2.0)
    };
    let line = if let (Some(g), Some(h)) = (centre(KEY_G), centre(KEY_H)) {
        f32::midpoint(g, h)
    } else {
        let (low, high) = layout
            .keys
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), key| {
                (low.min(key.x), high.max(key.x + key.w))
            });
        f32::midpoint(low, high)
    };
    let mut left = Vec::new();
    let mut right = Vec::new();
    for key in &layout.keys {
        let Some(name) = key.kanata_name() else {
            continue;
        };
        if key.x + key.w <= line + EPS {
            left.push(name);
        } else if key.x >= line - EPS {
            right.push(name);
        }
    }
    format!(
        "(defhands\n  (left {})\n  (right {}))\n",
        left.join(" "),
        right.join(" ")
    )
}

/// A `mwheel` or `movemouse` action: `(mwheel-up 50 120)`.
fn mouse_text(
    name: &str,
    direction: MouseDirection,
    interval: u16,
    distance: u16,
) -> Result<String, GenerateError> {
    if interval == 0 || !mouse_distance_fits(distance) {
        // the caller says where
        return Err(GenerateError::InvalidMouse {
            layer: LayerId(0),
            code: 0,
        });
    }
    Ok(format!(
        "({name}-{} {interval} {distance})",
        direction.kanata_name()
    ))
}

/// The `macro` action of `steps`: each step by kanata's name, a delay as its milliseconds.
fn macro_text(steps: &[MacroStep]) -> Result<String, GenerateError> {
    if !macro_fits(steps) {
        // the placeholder layer and key are replaced by `GenerateError::at(layer, code)` in `generate_on`
        return Err(GenerateError::InvalidMacro {
            layer: LayerId(0),
            code: 0,
        });
    }
    // inside a macro kanata reads a bare digit as a delay in ms: the digit keys go by their other name
    let key = |code: u16| {
        keys::kanata_name(code)
            .map(|name| match name.as_bytes() {
                [digit] if digit.is_ascii_digit() => format!("Digit{name}"),
                _ => name.to_owned(),
            })
            .ok_or(GenerateError::UnnamedKey(code))
    };
    let mut words = Vec::with_capacity(steps.len());
    for step in steps {
        words.push(match step {
            MacroStep::Key { code } => key(*code)?,
            MacroStep::KeyWithMods { mods, code } => {
                let prefix: String = mods.iter().map(|m| m.prefix()).collect();
                format!("{prefix}{}", key(*code)?)
            }
            MacroStep::Delay { ms } => ms.to_string(),
        });
    }
    Ok(format!("(macro {})", words.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Key, LayoutId};
    use crate::preset::{
        Layer, MACRO_MAX_DELAY_MS, MACRO_MAX_STEPS, Modifier, MouseButton, MouseTimings,
        TapHoldTimings,
    };
    use std::collections::BTreeMap;
    use std::path::Path;

    /// Compares with `tests/golden/<name>`; `UPDATE_GOLDEN=1` rewrites the file instead.
    fn golden(name: &str, actual: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(name);
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, actual).unwrap();
        }
        let want =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(actual, want, "{name} differs; UPDATE_GOLDEN=1 rewrites it");
    }

    fn key(code: u16, x: f32, y: f32) -> Key {
        Key {
            code,
            x,
            y,
            w: 1.0,
            h: 1.0,
            extra: None,
        }
    }

    /// Two rows: esc 1 2, then a s.
    fn tiny() -> Layout {
        Layout {
            name: "tiny".to_owned(),
            keys: vec![
                key(1, 0.0, 0.0),
                key(2, 1.0, 0.0),
                key(3, 2.0, 0.0),
                key(30, 0.0, 1.0),
                key(31, 1.0, 1.0),
            ],
        }
    }

    fn layer(id: u32, name: &str, keys: &[(u16, Action)]) -> Layer {
        Layer {
            id: LayerId(id),
            name: name.to_owned(),
            keys: keys.iter().cloned().collect::<BTreeMap<_, _>>(),
        }
    }

    fn preset(layers: Vec<Layer>) -> Preset {
        Preset {
            layers,
            ..Preset::new(LayoutId::Ansi)
        }
    }

    #[test]
    fn every_action_matches_the_golden_file() {
        let p = preset(vec![
            layer(
                0,
                "Base",
                &[
                    (2, Action::Key { code: 30 }),
                    (
                        3,
                        Action::KeyWithMods {
                            mods: [Modifier::RightShift, Modifier::LeftCtrl, Modifier::RightAlt]
                                .into(),
                            code: 31,
                        },
                    ),
                    (30, Action::NoOp),
                    (31, Action::LayerWhileHeld { layer: LayerId(1) }),
                ],
            ),
            layer(
                1,
                "Navigation",
                &[
                    (1, Action::Passthrough),
                    (3, Action::Key { code: 2 }),
                    (30, Action::LayerSwitch { layer: LayerId(0) }),
                    (31, Action::NoOp),
                ],
            ),
        ]);
        golden("actions.kbd", &generate_on(&p, &tiny()).unwrap());
    }

    fn tap_hold(
        variant: TapHoldVariant,
        hold: Hold,
        tap_timeout: Option<u16>,
        hold_timeout: Option<u16>,
    ) -> Action {
        Action::TapHold {
            variant,
            tap: 30,
            hold,
            tap_timeout,
            hold_timeout,
            prior_idle: None,
        }
    }

    fn tap_hold_text(p: &Preset) -> String {
        generate_on(p, &tiny()).unwrap()
    }

    #[test]
    fn each_tap_hold_variant_writes_its_action_with_the_presets_timings() {
        let ctrl = Hold::Modifier {
            modifier: Modifier::LeftCtrl,
        };
        for (variant, name) in [
            (TapHoldVariant::TapHold, "tap-hold"),
            (TapHoldVariant::TapHoldPress, "tap-hold-press"),
            (TapHoldVariant::TapHoldRelease, "tap-hold-release"),
        ] {
            let p = preset(vec![layer(
                0,
                "b",
                &[(2, tap_hold(variant, ctrl, None, None))],
            )]);
            let text = tap_hold_text(&p);
            assert!(text.contains(&format!("({name} 200 200 a lctl)")), "{text}");
        }
    }

    #[test]
    fn a_tap_hold_takes_the_presets_timings_or_its_own() {
        let ctrl = Hold::Modifier {
            modifier: Modifier::RightAlt,
        };
        let mut p = preset(vec![layer(
            0,
            "b",
            &[
                (2, tap_hold(TapHoldVariant::TapHold, ctrl, None, None)),
                (
                    3,
                    tap_hold(TapHoldVariant::TapHold, ctrl, Some(0), Some(350)),
                ),
            ],
        )]);
        p.tap_hold = TapHoldTimings {
            tap_timeout: 120,
            hold_timeout: 180,
        };
        let text = tap_hold_text(&p);
        assert!(text.contains("(tap-hold 120 180 a ralt)"), "{text}");
        assert!(text.contains("(tap-hold 0 350 a ralt)"), "{text}");
    }

    #[test]
    fn a_hold_timeout_of_0_is_refused_whether_the_key_or_the_preset_sets_it() {
        let ctrl = Hold::Modifier {
            modifier: Modifier::RightAlt,
        };
        let own = preset(vec![layer(
            0,
            "b",
            &[(
                30,
                tap_hold(TapHoldVariant::TapHold, ctrl, Some(10), Some(0)),
            )],
        )]);
        assert_eq!(
            generate_on(&own, &tiny()).unwrap_err(),
            GenerateError::InvalidTimeout {
                layer: LayerId(0),
                code: 30
            }
        );
        // the preset's own 0 counts where a tap-hold takes it, and only there
        let mut preset_wide = preset(vec![
            layer(
                0,
                "b",
                &[(2, tap_hold(TapHoldVariant::TapHold, ctrl, None, None))],
            ),
            layer(1, "c", &[]),
        ]);
        preset_wide.tap_hold.hold_timeout = 0;
        assert_eq!(
            generate_on(&preset_wide, &tiny()).unwrap_err(),
            GenerateError::InvalidTimeout {
                layer: LayerId(0),
                code: 2
            }
        );
        preset_wide.layers[0]
            .keys
            .insert(2, tap_hold(TapHoldVariant::TapHold, ctrl, None, Some(5)));
        assert!(generate_on(&preset_wide, &tiny()).is_ok());
        // a tap timeout of 0 is how kanata turns the repeat off
        let off = preset(vec![layer(
            0,
            "b",
            &[(2, tap_hold(TapHoldVariant::TapHold, ctrl, Some(0), None))],
        )]);
        assert!(tap_hold_text(&off).contains("(tap-hold 0 200 a ralt)"));
    }

    #[test]
    fn a_tap_hold_can_hold_a_layer() {
        let p = preset(vec![
            layer(
                0,
                "Base",
                &[(
                    2,
                    tap_hold(
                        TapHoldVariant::TapHoldRelease,
                        Hold::Layer { layer: LayerId(1) },
                        None,
                        None,
                    ),
                )],
            ),
            layer(1, "Navigation", &[]),
        ]);
        let text = tap_hold_text(&p);
        assert!(
            text.contains("(tap-hold-release 200 200 a (layer-while-held navigation))"),
            "{text}"
        );
        let missing = preset(vec![layer(
            0,
            "Base",
            &[(
                2,
                tap_hold(
                    TapHoldVariant::TapHold,
                    Hold::Layer { layer: LayerId(7) },
                    None,
                    None,
                ),
            )],
        )]);
        assert_eq!(
            generate_on(&missing, &tiny()).unwrap_err(),
            GenerateError::UnknownLayer(LayerId(7))
        );
        let unnamed = preset(vec![layer(
            0,
            "Base",
            &[(
                2,
                Action::TapHold {
                    variant: TapHoldVariant::TapHold,
                    tap: 0,
                    hold: Hold::Modifier {
                        modifier: Modifier::LeftShift,
                    },
                    tap_timeout: None,
                    hold_timeout: None,
                    prior_idle: None,
                },
            )],
        )]);
        assert_eq!(
            generate_on(&unnamed, &tiny()).unwrap_err(),
            GenerateError::UnnamedKey(0)
        );
    }

    fn one_shot(effect: Hold, timeout: Option<u16>) -> Action {
        Action::OneShot { effect, timeout }
    }

    #[test]
    fn a_one_shot_writes_one_shot_press_with_the_presets_timeout_or_its_own() {
        let shift = Hold::Modifier {
            modifier: Modifier::LeftShift,
        };
        let mut p = preset(vec![
            layer(
                0,
                "Base",
                &[
                    (2, one_shot(shift, None)),
                    (3, one_shot(shift, Some(1200))),
                    (30, one_shot(Hold::Layer { layer: LayerId(1) }, None)),
                ],
            ),
            layer(1, "Navigation", &[]),
        ]);
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(text.contains("(one-shot-press 500 lsft)"), "{text}");
        assert!(text.contains("(one-shot-press 1200 lsft)"), "{text}");
        assert!(
            text.contains("(one-shot-press 500 (layer-while-held navigation))"),
            "{text}"
        );
        assert!(text.contains(DEFCFG) && !text.contains(DEFCFG_PRESS));
        p.one_shot_timeout = 700;
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(text.contains("(one-shot-press 700 lsft)"), "{text}");
        assert!(text.contains("(one-shot-press 1200 lsft)"), "{text}");
    }

    #[test]
    fn a_one_shot_timeout_of_0_or_a_missing_layer_is_refused() {
        let shift = Hold::Modifier {
            modifier: Modifier::LeftShift,
        };
        let own = preset(vec![layer(0, "b", &[(30, one_shot(shift, Some(0)))])]);
        assert_eq!(
            generate_on(&own, &tiny()).unwrap_err(),
            GenerateError::InvalidOneShotTimeout {
                layer: LayerId(0),
                code: 30
            }
        );
        let mut wide = preset(vec![layer(0, "b", &[(2, one_shot(shift, None))])]);
        wide.one_shot_timeout = 0;
        assert_eq!(
            generate_on(&wide, &tiny()).unwrap_err(),
            GenerateError::InvalidOneShotTimeout {
                layer: LayerId(0),
                code: 2
            }
        );
        wide.layers[0].keys.insert(2, one_shot(shift, Some(5)));
        assert!(generate_on(&wide, &tiny()).is_ok());
        let missing = preset(vec![layer(
            0,
            "b",
            &[(2, one_shot(Hold::Layer { layer: LayerId(7) }, None))],
        )]);
        assert_eq!(
            generate_on(&missing, &tiny()).unwrap_err(),
            GenerateError::UnknownLayer(LayerId(7))
        );
    }

    #[test]
    fn a_unicode_action_writes_the_codepoint_in_hex() {
        let p = preset(vec![layer(
            0,
            "b",
            &[
                (2, Action::Unicode { codepoint: 0x1F686 }),
                (3, Action::Unicode { codepoint: 0xE1 }),
                // the characters a config would have to quote
                (30, Action::Unicode { codepoint: 0x28 }),
                (31, Action::Unicode { codepoint: 0x22 }),
            ],
        )]);
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(text.contains("(unicode U+1F686)"), "{text}");
        assert!(text.contains("(unicode U+00E1)"), "{text}");
        assert!(text.contains("(unicode U+0028)"), "{text}");
        assert!(text.contains("(unicode U+0022)"), "{text}");
    }

    #[test]
    fn a_codepoint_that_cannot_be_typed_is_refused_where_it_is() {
        for codepoint in [0, 0x0A, 0x7F, 0xD800, 0x11_0000] {
            let p = preset(vec![layer(0, "b", &[(31, Action::Unicode { codepoint })])]);
            assert_eq!(
                generate_on(&p, &tiny()).unwrap_err(),
                GenerateError::InvalidUnicode {
                    layer: LayerId(0),
                    code: 31
                },
                "{codepoint:#x}"
            );
        }
    }

    #[test]
    fn the_mouse_actions_write_their_names_and_take_the_presets_values_or_their_own() {
        let mut p = preset(vec![layer(
            0,
            "b",
            &[
                (
                    2,
                    Action::MouseButton {
                        button: MouseButton::Left,
                    },
                ),
                (
                    3,
                    Action::MouseButton {
                        button: MouseButton::Back,
                    },
                ),
                (
                    30,
                    Action::MouseWheel {
                        direction: MouseDirection::Up,
                        interval: None,
                        distance: None,
                    },
                ),
                (
                    31,
                    Action::MouseMove {
                        direction: MouseDirection::Right,
                        interval: Some(4),
                        distance: None,
                    },
                ),
            ],
        )]);
        let text = generate_on(&p, &tiny()).unwrap();
        for want in [
            "mlft",
            "mbck",
            "(mwheel-up 50 120)",
            "(movemouse-right 4 1)",
        ] {
            assert!(text.contains(want), "{want} in {text}");
        }
        p.mouse = MouseTimings {
            wheel_interval: 20,
            wheel_distance: 240,
            move_interval: 8,
            move_distance: 6,
        };
        p.layers[0].keys.insert(
            31,
            Action::MouseMove {
                direction: MouseDirection::Down,
                interval: None,
                distance: Some(9),
            },
        );
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(text.contains("(mwheel-up 20 240)"), "{text}");
        assert!(text.contains("(movemouse-down 8 9)"), "{text}");
    }

    #[test]
    fn a_mouse_interval_of_0_or_a_distance_out_of_range_is_refused_where_it_is() {
        let at = |interval, distance| {
            let p = preset(vec![layer(
                0,
                "b",
                &[(
                    31,
                    Action::MouseWheel {
                        direction: MouseDirection::Down,
                        interval,
                        distance,
                    },
                )],
            )]);
            generate_on(&p, &tiny())
        };
        let refused = GenerateError::InvalidMouse {
            layer: LayerId(0),
            code: 31,
        };
        assert_eq!(at(Some(0), None).unwrap_err(), refused);
        assert_eq!(at(None, Some(0)).unwrap_err(), refused);
        assert_eq!(at(None, Some(30001)).unwrap_err(), refused);
        assert!(at(Some(1), Some(30000)).is_ok());
        // the preset's own values count as well
        let mut p = preset(vec![layer(
            0,
            "b",
            &[(
                2,
                Action::MouseMove {
                    direction: MouseDirection::Up,
                    interval: None,
                    distance: None,
                },
            )],
        )]);
        p.mouse.move_interval = 0;
        assert_eq!(
            generate_on(&p, &tiny()).unwrap_err(),
            GenerateError::InvalidMouse {
                layer: LayerId(0),
                code: 2
            }
        );
    }

    #[test]
    fn only_the_press_and_release_variants_process_unmapped_keys() {
        let ctrl = Hold::Modifier {
            modifier: Modifier::LeftCtrl,
        };
        let with = |variant| {
            tap_hold_text(&preset(vec![layer(
                0,
                "b",
                &[(2, tap_hold(variant, ctrl, None, None))],
            )]))
        };
        let plain = with(TapHoldVariant::TapHold);
        assert!(
            plain.contains(DEFCFG) && !plain.contains(DEFCFG_PRESS),
            "{plain}"
        );
        for variant in [TapHoldVariant::TapHoldPress, TapHoldVariant::TapHoldRelease] {
            let text = with(variant);
            assert!(
                text.contains(DEFCFG_PRESS) && !text.contains(DEFCFG),
                "{text}"
            );
            assert_eq!(text.matches("(defcfg").count(), 1, "{text}");
            assert!(is_generated(&text));
        }
        assert!(is_generated(&plain));
        assert!(!is_generated("(defcfg process-unmapped-keys yes)"));
    }

    fn tap_hold_with_idle(variant: TapHoldVariant, prior_idle: Option<u16>) -> Preset {
        tap_hold_on(2, variant, prior_idle)
    }

    fn tap_hold_on(code: u16, variant: TapHoldVariant, prior_idle: Option<u16>) -> Preset {
        preset(vec![layer(
            0,
            "b",
            &[(
                code,
                Action::TapHold {
                    variant,
                    tap: 30,
                    hold: Hold::Modifier {
                        modifier: Modifier::LeftShift,
                    },
                    tap_timeout: None,
                    hold_timeout: Some(180),
                    prior_idle,
                },
            )],
        )])
    }

    #[test]
    fn a_prior_idle_is_the_trailing_option_of_every_variant() {
        for variant in TapHoldVariant::ALL {
            let text = tap_hold_text(&tap_hold_with_idle(variant, Some(150)));
            assert!(
                text.contains(" (require-prior-idle 150))"),
                "{variant:?}: {text}"
            );
            let none = tap_hold_text(&tap_hold_with_idle(variant, None));
            assert!(!none.contains("require-prior-idle"), "{none}");
        }
    }

    #[test]
    fn an_opposite_hand_takes_its_hold_timeout_first_and_its_tap_repeat_as_an_option() {
        let text = tap_hold_text(&tap_hold_with_idle(
            TapHoldVariant::TapHoldOppositeHand,
            Some(120),
        ));
        assert!(
            text.contains(
                "(tap-hold-opposite-hand 180 a lsft (tap-repress-timeout 200) (require-prior-idle 120))"
            ),
            "{text}"
        );
        let mut p = tap_hold_with_idle(TapHoldVariant::TapHoldOppositeHandRelease, None);
        p.tap_hold.tap_timeout = 0;
        let text = tap_hold_text(&p);
        assert!(
            text.contains("(tap-hold-opposite-hand-release 180 a lsft)"),
            "{text}"
        );
        assert!(text.contains(DEFCFG_PRESS), "{text}");
    }

    /// Q G H P on one row, the space bar under them across the line between G and H.
    fn split() -> Layout {
        let mut space = key(57, 0.5, 1.0);
        space.w = 2.5;
        Layout {
            name: "split".to_owned(),
            keys: vec![
                key(16, 0.0, 0.0),
                key(34, 1.0, 0.0),
                key(35, 2.0, 0.0),
                key(25, 3.0, 0.0),
                space,
            ],
        }
    }

    #[test]
    fn the_hands_are_written_once_for_an_opposite_hand_from_the_layouts_halves() {
        let p = tap_hold_on(16, TapHoldVariant::TapHoldOppositeHand, None);
        let text = generate_on(&p, &split()).unwrap();
        assert!(
            text.contains(&format!(
                "{DEFCFG_PRESS}\n(defhands\n  (left q g)\n  (right h p))\n\n(defsrc\n"
            )),
            "{text}"
        );
        assert_eq!(text.matches("(defhands").count(), 1, "{text}");
        // the same text each time, and none where no key needs it
        assert_eq!(generate_on(&p, &split()).unwrap(), text);
        let plain = tap_hold_with_idle(TapHoldVariant::TapHoldRelease, Some(100));
        assert!(!tap_hold_text(&plain).contains("defhands"));
    }

    #[test]
    fn a_layout_without_g_and_h_is_split_in_the_middle() {
        let p = tap_hold_with_idle(TapHoldVariant::TapHoldOppositeHand, None);
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(
            text.contains("(defhands\n  (left esc a)\n  (right 2))\n"),
            "{text}"
        );
    }

    fn dance(steps: Vec<MacroStep>, timeout: Option<u16>) -> Preset {
        preset(vec![layer(
            0,
            "b",
            &[(2, Action::TapDance { steps, timeout })],
        )])
    }

    #[test]
    fn a_tap_dance_writes_a_key_for_each_count_of_taps() {
        let steps = vec![
            MacroStep::Key { code: 30 },
            MacroStep::KeyWithMods {
                mods: [Modifier::LeftCtrl].into(),
                code: 46,
            },
            MacroStep::Key { code: 2 },
        ];
        let text = generate_on(&dance(steps.clone(), None), &tiny()).unwrap();
        assert!(text.contains("(tap-dance 200 (a C-c 1))"), "{text}");
        let text = generate_on(&dance(steps, Some(350)), &tiny()).unwrap();
        assert!(text.contains("(tap-dance 350 (a C-c 1))"), "{text}");
        assert!(text.contains(DEFCFG) && !text.contains(DEFCFG_PRESS));
    }

    #[test]
    fn a_tap_dance_outside_its_limits_is_refused_where_it_is() {
        let key = MacroStep::Key { code: 30 };
        let refused = GenerateError::InvalidTapDance {
            layer: LayerId(0),
            code: 2,
        };
        for bad in [
            dance(vec![key.clone()], None),
            dance(std::iter::repeat_n(key.clone(), 9).collect(), None),
            dance(vec![key.clone(), MacroStep::Delay { ms: 5 }], None),
            dance(vec![key.clone(), key.clone()], Some(0)),
        ] {
            assert_eq!(generate_on(&bad, &tiny()).unwrap_err(), refused);
        }
    }

    #[test]
    fn a_caps_word_writes_its_timeout_and_its_toggle() {
        let with = |toggle, timeout| {
            generate_on(
                &preset(vec![layer(
                    0,
                    "b",
                    &[(2, Action::CapsWord { toggle, timeout })],
                )]),
                &tiny(),
            )
        };
        assert!(with(false, None).unwrap().contains("(caps-word 2000)"));
        assert!(
            with(true, Some(900))
                .unwrap()
                .contains("(caps-word-toggle 900)")
        );
        assert_eq!(
            with(false, Some(0)).unwrap_err(),
            GenerateError::InvalidCapsWordTimeout {
                layer: LayerId(0),
                code: 2
            }
        );
    }

    fn macro_of(steps: Vec<MacroStep>) -> Preset {
        preset(vec![layer(0, "b", &[(2, Action::Macro { steps })])])
    }

    #[test]
    fn a_macro_writes_its_steps_in_order() {
        let text = generate_on(
            &macro_of(vec![
                MacroStep::Key { code: 35 },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftCtrl, Modifier::LeftShift].into(),
                    code: 20,
                },
                MacroStep::Delay { ms: 250 },
                MacroStep::Key { code: 57 },
            ]),
            &tiny(),
        )
        .unwrap();
        assert!(text.contains("(macro h C-S-t 250 spc)"), "{text}");
    }

    #[test]
    fn a_macro_writes_the_digit_keys_by_their_other_name() {
        // a bare 0 to 9 is a delay inside a macro, so the digits are Digit0 to Digit9, with and without modifiers
        let text = generate_on(
            &macro_of(vec![
                MacroStep::Key { code: 2 },
                MacroStep::Key { code: 11 },
                MacroStep::Delay { ms: 5 },
                MacroStep::KeyWithMods {
                    mods: [Modifier::LeftShift].into(),
                    code: 10,
                },
                MacroStep::Key { code: 79 },
            ]),
            &tiny(),
        )
        .unwrap();
        assert!(
            text.contains("(macro Digit1 Digit0 5 S-Digit9 kp1)"),
            "{text}"
        );
        // a key outside a macro keeps its plain name
        let plain = preset(vec![layer(0, "b", &[(2, Action::Key { code: 2 })])]);
        assert!(!generate_on(&plain, &tiny()).unwrap().contains("Digit"));
    }

    #[test]
    fn a_macro_outside_its_limits_is_refused_with_its_key() {
        let refused = |steps| generate_on(&macro_of(steps), &tiny()).unwrap_err();
        let at = GenerateError::InvalidMacro {
            layer: LayerId(0),
            code: 2,
        };
        assert_eq!(refused(vec![]), at);
        assert_eq!(refused(vec![MacroStep::Delay { ms: 0 }]), at);
        assert_eq!(
            refused(vec![MacroStep::Delay {
                ms: MACRO_MAX_DELAY_MS + 1
            }]),
            at
        );
        assert_eq!(
            refused(vec![MacroStep::Key { code: 30 }; MACRO_MAX_STEPS + 1]),
            at
        );
        let edge = vec![MacroStep::Key { code: 30 }; MACRO_MAX_STEPS];
        assert!(generate_on(&macro_of(edge), &tiny()).is_ok());
        assert_eq!(
            refused(vec![MacroStep::Key { code: 0 }]),
            GenerateError::UnnamedKey(0)
        );
    }

    #[test]
    fn the_settings_reach_the_defcfg() {
        let mut p = preset(vec![layer(0, "b", &[])]);
        assert!(generate_on(&p, &tiny()).unwrap().contains(DEFCFG));
        p.process_unmapped_keys = true;
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(
            text.contains(DEFCFG_PRESS) && !text.contains(DEFCFG),
            "{text}"
        );
        p.process_unmapped_keys = false;
        p.excluded_devices = ["Keychron K2".to_owned(), "Das \"K\" 4".to_owned()].into();
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(
            text.contains(
                "(defcfg\n  process-unmapped-keys no\n  delegate-to-first-layer yes\n  linux-dev-names-exclude (r#\"Das \"K\" 4\"# \"Keychron K2\")\n)\n"
            ),
            "{text}"
        );
        assert_eq!(text.matches("(defcfg").count(), 1);
        assert!(is_generated(&text));
        // both together
        p.process_unmapped_keys = true;
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(text.contains(
            "process-unmapped-keys yes\n  delegate-to-first-layer yes\n  linux-dev-names-exclude ("
        ));
        assert!(is_generated(&text));
    }

    /// A device name comes from the system: whatever it holds, it cannot end its string, start another form or add a
    /// second `defcfg` option.
    #[test]
    fn a_hostile_device_name_stays_inside_its_string() {
        let mut p = preset(vec![layer(0, "b", &[])]);
        for name in [
            "x\") (danger-enable-cmd yes) (\"",
            "x\" danger-enable-cmd yes \"",
            "x\"\n)\n(defcfg danger-enable-cmd yes",
            "x;; comment",
            "#| open",
            "x\\",
            "r#\"",
        ] {
            p.excluded_devices = [name.to_owned()].into();
            match generate_on(&p, &tiny()) {
                Ok(text) => {
                    assert_eq!(text.matches("(defcfg").count(), 1, "{name:?}");
                    assert!(!name.contains('\n') && !name.contains("\"#"), "{name:?}");
                    let line = text
                        .lines()
                        .find(|l| l.contains("linux-dev-names-exclude"))
                        .unwrap();
                    // one string, whose end is the line's end
                    let atom = devices::config_atom(name).unwrap();
                    assert_eq!(line, format!("  linux-dev-names-exclude ({atom})"));
                }
                Err(e) => assert_eq!(e, GenerateError::UnwritableDevice(name.to_owned())),
            }
        }
        p.excluded_devices = ["a\nb".to_owned()].into();
        assert_eq!(
            generate_on(&p, &tiny()),
            Err(GenerateError::UnwritableDevice("a\nb".to_owned()))
        );
    }

    /// The options of #48 follow the keyboards to leave alone, the named ones first and then the raw list as given, and a
    /// preset with none has the bytes it had before.
    #[test]
    fn the_defcfg_options_reach_the_defcfg() {
        use crate::defcfg_options::{DetectMode, RawOption, RepeatRate};
        let mut p = preset(vec![layer(0, "b", &[])]);
        assert!(generate_on(&p, &tiny()).unwrap().contains(DEFCFG));
        p.excluded_devices = ["Keychron K2".to_owned()].into();
        p.defcfg = DefcfgOptions {
            continue_if_no_devs_found: true,
            device_detect_mode: Some(DetectMode::KeyboardOnly),
            rapid_event_delay: 20,
            drop_hardware_repeat: true,
            x11_repeat: Some(RepeatRate {
                delay: 400,
                rate: 50,
            }),
            raw: vec![RawOption {
                name: "linux-use-trackpoint-property".to_owned(),
                value: "yes".to_owned(),
            }],
            ..DefcfgOptions::default()
        };
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(
            text.contains(concat!(
                "(defcfg\n  process-unmapped-keys no\n  delegate-to-first-layer yes\n",
                "  linux-dev-names-exclude (\"Keychron K2\")\n",
                "  linux-continue-if-no-devs-found yes\n",
                "  linux-device-detect-mode keyboard-only\n",
                "  rapid-event-delay 20\n",
                "  allow-hardware-repeat no\n",
                "  linux-x11-repeat-delay-rate 400,50\n",
                "  linux-use-trackpoint-property yes\n",
                ")\n"
            )),
            "{text}"
        );
        assert_eq!(text.matches("(defcfg").count(), 1);
        assert!(is_generated(&text));
    }

    /// `block-unmapped-keys` works only with `process-unmapped-keys yes`, so the config has both.
    #[test]
    fn blocking_unmapped_keys_turns_processing_on() {
        let mut p = preset(vec![layer(0, "b", &[])]);
        p.defcfg.block_unmapped_keys = true;
        assert!(p.forces_unmapped_keys() && p.processes_unmapped_keys());
        let text = generate_on(&p, &tiny()).unwrap();
        assert!(text.contains("process-unmapped-keys yes"), "{text}");
        assert!(text.contains("  block-unmapped-keys yes\n"), "{text}");
    }

    /// A preset file edited by hand with a raw option the page would refuse does not generate.
    #[test]
    fn a_refused_raw_option_does_not_generate() {
        use crate::defcfg_options::{RawError, RawOption};
        let mut p = preset(vec![layer(0, "b", &[])]);
        for (name, value, error) in [
            (
                "danger-enable-cmd",
                "yes",
                RawError::Danger("danger-enable-cmd".to_owned()),
            ),
            (
                "linux-dev",
                "(/dev/input/event0)",
                RawError::Owned("linux-dev".to_owned()),
            ),
            (
                "x",
                "yes)\n(defcfg danger-enable-cmd yes",
                RawError::Value("x".to_owned()),
            ),
        ] {
            p.defcfg.raw = vec![RawOption {
                name: name.to_owned(),
                value: value.to_owned(),
            }];
            assert_eq!(
                generate_on(&p, &tiny()),
                Err(GenerateError::DefcfgOption(error))
            );
        }
    }

    #[test]
    fn modifier_sets_are_ordered_whatever_the_input() {
        let a = Action::KeyWithMods {
            mods: [Modifier::LeftMeta, Modifier::LeftShift].into(),
            code: 30,
        };
        let b = Action::KeyWithMods {
            mods: [Modifier::LeftShift, Modifier::LeftMeta].into(),
            code: 30,
        };
        let g = |a| generate_on(&preset(vec![layer(0, "b", &[(1, a)])]), &tiny()).unwrap();
        assert_eq!(g(a), g(b));
    }

    #[test]
    fn layer_names_are_sanitised_and_unique_in_the_golden_file() {
        let names = [
            "Base Layer!",
            "base layer",
            "Ünïcode ñ",
            "  ",
            "(a;b)$c",
            "Base-Layer",
            "日本",
            "123",
        ];
        let layers = names
            .iter()
            .zip(0..)
            .map(|(n, i)| layer(i, n, &[]))
            .collect();
        let p = preset(layers);
        assert_eq!(
            layer_names(&p),
            [
                "base-layer",
                "base-layer-2",
                "n-code",
                "layer",
                "a-b-c",
                "base-layer-3",
                "layer-2",
                "123"
            ]
        );
        golden("layer_names.kbd", &generate_on(&p, &tiny()).unwrap());
    }

    #[test]
    fn sanitising_rules() {
        assert_eq!(sanitize_layer_name("--A  b__C--"), "a-b-c");
        assert_eq!(sanitize_layer_name(""), "layer");
        assert_eq!(sanitize_layer_name("\n"), "layer");
    }

    #[test]
    fn same_preset_same_bytes_and_no_dangerous_options() {
        let p = Preset::new(LayoutId::Abnt2);
        let out = generate(&p).unwrap();
        assert_eq!(out, generate(&p.clone()).unwrap());
        for banned in ["danger-enable-cmd", "danger-tcp-allow-keylogging"] {
            assert!(!out.contains(banned), "{banned}");
        }
        assert_eq!(out.matches("(defcfg").count(), 1);
        assert!(out.contains(DEFCFG));
        assert!(out.starts_with(";; generated by kanata-gui, do not edit."));
    }

    #[test]
    fn display_names_cannot_inject_text() {
        let p = preset(vec![layer(0, "x)\n(defcfg danger-enable-cmd yes)", &[])]);
        let out = generate_on(&p, &tiny()).unwrap();
        assert_eq!(out.matches("(defcfg").count(), 1, "{out}");
        assert_eq!(out.matches('(').count(), out.matches(')').count(), "{out}");
        assert!(
            out.contains("(deflayer x-defcfg-danger-enable-cmd-yes\n"),
            "{out}"
        );
    }

    #[test]
    fn bad_presets_are_refused() {
        let t = tiny();
        let bad = |layers| generate_on(&preset(layers), &t).unwrap_err();
        assert_eq!(bad(vec![]), GenerateError::NoLayers);
        let mut old = preset(vec![layer(0, "a", &[])]);
        old.schema = SCHEMA + 1;
        assert_eq!(
            generate_on(&old, &t).unwrap_err(),
            GenerateError::SchemaMismatch { found: SCHEMA + 1 }
        );
        assert_eq!(
            bad(vec![layer(0, "a", &[]), layer(0, "b", &[])]),
            GenerateError::DuplicateLayerId(LayerId(0))
        );
        assert_eq!(
            bad(vec![layer(
                0,
                "a",
                &[(1, Action::LayerSwitch { layer: LayerId(9) })]
            )]),
            GenerateError::UnknownLayer(LayerId(9))
        );
        assert_eq!(
            bad(vec![layer(0, "a", &[(99, Action::NoOp)])]),
            GenerateError::KeyNotInLayout {
                layer: LayerId(0),
                code: 99
            }
        );
        assert_eq!(
            bad(vec![layer(0, "a", &[(1, Action::Key { code: 0 })])]),
            GenerateError::UnnamedKey(0)
        );
    }

    fn chord(keys: &[u16], action: Action) -> crate::preset::Chord {
        crate::preset::Chord::new(keys.iter().copied().collect(), action)
    }

    #[test]
    fn chords_are_a_defchordsv2_and_force_concurrent_tap_hold() {
        let t = tiny();
        let mut p = preset(vec![layer(0, "base", &[]), layer(1, "nav", &[])]);
        let plain = generate_on(&p, &t).unwrap();
        assert!(!plain.contains("concurrent-tap-hold"), "{plain}");
        assert!(!plain.contains("defchordsv2"), "{plain}");

        let mut second = chord(&[30, 31, 2], Action::LayerSwitch { layer: LayerId(1) });
        second.timeout = 80;
        second.release = crate::preset::ChordRelease::AllReleased;
        second.disabled_layers.insert(LayerId(1));
        p.chords = vec![chord(&[30, 31], Action::Key { code: 1 }), second];
        let text = generate_on(&p, &t).unwrap();
        assert!(
            text.contains("  delegate-to-first-layer yes\n  concurrent-tap-hold yes\n)\n"),
            "{text}"
        );
        assert!(!text.contains("chords-v2-min-idle"), "{text}");
        assert!(
            text.ends_with(
                "\n(defchordsv2\n  (a s) esc 50 first-release ()\n  (1 a s) (layer-switch nav) 80 all-released (nav)\n)\n"
            ),
            "{text}"
        );

        p.chords_min_idle = 30;
        let text = generate_on(&p, &t).unwrap();
        assert!(
            text.contains("  concurrent-tap-hold yes\n  chords-v2-min-idle 30\n)\n"),
            "{text}"
        );
    }

    #[test]
    fn a_chord_kanata_would_refuse_is_an_error() {
        let t = tiny();
        let base = preset(vec![layer(0, "base", &[])]);
        let with = |chords: Vec<crate::preset::Chord>| {
            let mut p = base.clone();
            p.chords = chords;
            generate_on(&p, &t).unwrap_err()
        };
        let one = GenerateError::InvalidChord { chord: 0 };
        let two = GenerateError::InvalidChord { chord: 1 };
        assert_eq!(with(vec![chord(&[30], Action::Key { code: 1 })]), one);
        assert_eq!(with(vec![chord(&[30, 99], Action::Key { code: 1 })]), one);
        assert_eq!(with(vec![chord(&[30, 31], Action::Passthrough)]), one);
        let mut zero = chord(&[30, 31], Action::Key { code: 1 });
        zero.timeout = 0;
        assert_eq!(with(vec![zero]), one);
        assert_eq!(
            with(vec![
                chord(&[30, 31], Action::Key { code: 1 }),
                chord(&[31, 30], Action::Key { code: 2 })
            ]),
            two
        );
        assert_eq!(
            with(vec![chord(&[30, 31], Action::Macro { steps: Vec::new() })]),
            one
        );
        assert_eq!(
            with(vec![chord(
                &[30, 31],
                Action::LayerSwitch { layer: LayerId(9) }
            )]),
            GenerateError::UnknownLayer(LayerId(9))
        );
        let mut off = chord(&[30, 31], Action::Key { code: 1 });
        off.disabled_layers.insert(LayerId(7));
        assert_eq!(with(vec![off]), GenerateError::UnknownLayer(LayerId(7)));

        let mut idle = base.clone();
        idle.chords = vec![chord(&[30, 31], Action::Key { code: 1 })];
        idle.chords_min_idle = 2;
        assert_eq!(
            generate_on(&idle, &t).unwrap_err(),
            GenerateError::InvalidChordsIdle
        );
    }

    fn sequence(keys: &[u16], action: Action) -> crate::preset::Sequence {
        crate::preset::Sequence {
            keys: keys.to_vec(),
            action,
        }
    }

    #[test]
    fn leader_sequences_are_virtual_keys_pressed_by_a_defseq() {
        let t = tiny();
        let mut p = preset(vec![layer(0, "base", &[(1, Action::Leader)])]);
        let plain = generate_on(&p, &t).unwrap();
        assert!(plain.contains(" sldr "), "{plain}");
        assert!(
            !plain.contains("defseq") && !plain.contains("sequence-"),
            "{plain}"
        );

        p.sequences = vec![
            sequence(&[30, 31], Action::Key { code: 2 }),
            sequence(&[2, 3], Action::LayerSwitch { layer: LayerId(0) }),
        ];
        p.sequence_timeout = 600;
        p.sequence_input_mode = SequenceInputMode::VisibleBackspaced;
        let text = generate_on(&p, &t).unwrap();
        assert!(
            text.contains("  sequence-timeout 600\n  sequence-input-mode visible-backspaced\n)\n"),
            "{text}"
        );
        assert!(
            text.ends_with(
                "\n(defvirtualkeys\n  seq-1 1\n  seq-2 (layer-switch base)\n)\n\n(defseq\n  seq-1 (a s)\n  seq-2 (Digit1 Digit2)\n)\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn a_sequence_kanata_would_refuse_is_an_error() {
        let t = tiny();
        let base = preset(vec![layer(0, "base", &[])]);
        let with = |sequences: Vec<crate::preset::Sequence>| {
            let mut p = base.clone();
            p.sequences = sequences;
            generate_on(&p, &t).unwrap_err()
        };
        let one = GenerateError::InvalidSequence { sequence: 0 };
        let two = GenerateError::InvalidSequence { sequence: 1 };
        let key = Action::Key { code: 1 };
        assert_eq!(with(vec![sequence(&[], key.clone())]), one);
        assert_eq!(with(vec![sequence(&[30; 9], key.clone())]), one);
        assert_eq!(with(vec![sequence(&[30], Action::Leader)]), one);
        assert_eq!(with(vec![sequence(&[30], Action::Passthrough)]), one);
        assert_eq!(
            with(vec![
                sequence(&[30, 31], key.clone()),
                sequence(&[30], key.clone())
            ]),
            two
        );
        assert_eq!(
            with(vec![
                sequence(&[30], key.clone()),
                sequence(&[30, 31], key.clone())
            ]),
            two
        );
        assert_eq!(
            with(vec![sequence(&[30], Action::Macro { steps: Vec::new() })]),
            one
        );
        assert_eq!(
            with(vec![sequence(&[0], key.clone())]),
            GenerateError::UnnamedKey(0)
        );
        let mut zero = base.clone();
        zero.sequence_timeout = 0;
        assert_eq!(
            generate_on(&zero, &t).unwrap_err(),
            GenerateError::InvalidSequenceTimeout
        );
    }

    /// ADR 0029: a claimed keyboard's instance reads that keyboard only, with no exclusion of the preset's; the default
    /// instance excludes every claimed name besides the preset's own; both run on with no keyboard found, overriding the
    /// preset's own value of that option. With no claim the config is the preset's as before.
    #[test]
    fn the_device_options_follow_the_instance() {
        let mut p = Preset::new(LayoutId::Ansi);
        p.excluded_devices = ["Mouse".to_owned()].into();
        let claims = vec![Claim {
            name: "Keychron K2".into(),
            instance: 1,
            port: 21_001,
        }];
        assert_eq!(Devices::of(InstanceId::Default, &[]), Devices::Alone);
        assert_eq!(
            generate_for(&p, &Devices::Alone).unwrap(),
            generate(&p).unwrap()
        );
        let default = generate_for(&p, &Devices::of(InstanceId::Default, &claims)).unwrap();
        assert!(
            default.contains(
                "  linux-dev-names-exclude (\"Keychron K2\" \"Mouse\")\n  linux-continue-if-no-devs-found yes\n)\n"
            ),
            "{default}"
        );
        let keyboard = generate_for(&p, &Devices::of(InstanceId::Keyboard(1), &claims)).unwrap();
        assert!(
            keyboard.contains(
                "delegate-to-first-layer yes\n  linux-dev-names-include (\"Keychron K2\")\n  linux-continue-if-no-devs-found yes\n)\n"
            ),
            "{keyboard}"
        );
        assert!(!keyboard.contains("linux-dev-names-exclude"), "{keyboard}");
        for text in [&default, &keyboard] {
            assert_eq!(text.matches("(defcfg").count(), 1);
            assert_eq!(text.matches("linux-continue-if-no-devs-found").count(), 1);
            assert!(is_generated(text));
        }
        // the rest of the config is the preset's
        let rest = |text: &str| text.split_once("(defsrc").map(|(_, r)| r.to_owned());
        assert_eq!(
            rest(keyboard.as_str()),
            rest(generate(&p).unwrap().as_str())
        );
        assert_eq!(
            generate_for(
                &p,
                &Devices::Keyboard {
                    name: "a\nb".into()
                }
            ),
            Err(GenerateError::UnwritableDevice("a\nb".into()))
        );
    }

    /// A preset's own `linux-continue-if-no-devs-found` gives way to the instance's.
    #[test]
    fn the_instance_overrides_the_continue_option() {
        let text = "x\n(defcfg\n  a b\n  linux-continue-if-no-devs-found no\n)\n(defsrc)\n";
        assert_eq!(
            with_device_lines(text, &["  c d".to_owned()]),
            Ok(
                "x\n(defcfg\n  a b\n  c d\n  linux-continue-if-no-devs-found yes\n)\n(defsrc)\n"
                    .to_owned()
            )
        );
        assert_eq!(
            with_device_lines("(defsrc)\n", &[]),
            Err(GenerateError::NoDefcfg)
        );
        assert_eq!(
            Devices::of(InstanceId::Keyboard(2), &[]),
            Devices::Unclaimed
        );
        assert_eq!(
            generate_for(&Preset::new(LayoutId::Ansi), &Devices::Unclaimed),
            Err(GenerateError::Unclaimed)
        );
    }
}
