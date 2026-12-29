//! The first pass (ADR 0030): the top-level forms of the text, read with upstream's own `sexpr::parse`, and its `defcfg`
//! options: those the model holds become the preset's `DefcfgOptions`, the rest block the conversion.

use kanata_gui_core::defcfg_options::{DefcfgOptions, DetectMode, RawOption, RepeatRate};
use kanata_parser::cfg::sexpr::{self, SExpr};

use crate::hands::{self, Hands};
use crate::reason::Reason;

/// The forms whose meaning the model can hold: what they say is read from the compiled config, not from the form.
const KNOWN: [&str; 8] = [
    "defcfg",
    "defhands",
    "defsrc",
    "deflayer",
    "deflayermap",
    "defalias",
    "defvar",
    "deftemplate",
];

/// The `defcfg` options read from the compiled config (`lib.rs`, `settings`) instead of from the text.
const HELD: [&str; 6] = [
    "process-unmapped-keys",
    "linux-dev-names-exclude",
    "delegate-to-first-layer",
    "sequence-timeout",
    "sequence-input-mode",
    "chords-v2-min-idle",
];

/// What the first pass found.
pub struct Scan {
    pub reasons: Vec<Reason>,
    /// The `defcfg` options the preset keeps, other than the ones `settings` reads.
    pub defcfg: DefcfgOptions,
    /// The text has an `include`, which no file can satisfy here: the second pass would only fail on it.
    pub includes: bool,
    /// What the text says about the opposite-hand tap-holds (`hands.rs`).
    pub hands: Hands,
}

/// The reasons of the top-level forms and the options of `text`.
///
/// # Errors
/// kanata's message, when its reader does not take the text.
pub fn scan(text: &str) -> Result<Scan, String> {
    let tops = sexpr::parse(text, "preset").map_err(|e| e.msg)?;
    let mut scan = Scan {
        reasons: Vec::new(),
        defcfg: DefcfgOptions::default(),
        includes: false,
        hands: hands::read(&tops),
    };
    for top in &tops {
        let Some((SExpr::Atom(head), rest)) = top.t.split_first() else {
            continue;
        };
        let name = head.t.as_str();
        if name == "defcfg" {
            options(rest, &mut scan.defcfg, &mut scan.reasons);
        } else if !KNOWN.contains(&name) {
            scan.includes |= name == "include";
            push(&mut scan.reasons, Reason::Form(name.to_owned()));
        }
    }
    Ok(scan)
}

/// Adds `reason` unless the list has it.
pub fn push(reasons: &mut Vec<Reason>, reason: Reason) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

/// The options of a `defcfg`, in pairs of a name and a value: each the model holds goes in `held` (a field of its own, or
/// the raw list), and each `DefcfgOptions::check` refuses (`danger-*`, the generator's own) is a reason.
fn options(pairs: &[SExpr], held: &mut DefcfgOptions, reasons: &mut Vec<Reason>) {
    for pair in pairs.chunks(2) {
        let (Some(SExpr::Atom(name)), Some(value)) = (pair.first(), pair.get(1)) else {
            continue;
        };
        if HELD.contains(&name.t.as_str()) {
            continue;
        }
        let span = value.span();
        let content: &str = &span.file_content;
        let Some(written) = content.get(span.start()..span.end()) else {
            continue;
        };
        if !named(held, &name.t, written.trim()) {
            held.raw.push(RawOption {
                name: name.t.clone(),
                value: written.trim().to_owned(),
            });
        }
    }
    for (at, option) in held.raw.iter().enumerate() {
        let twice = held.raw[..at].iter().any(|o| o.name == option.name);
        if (twice || option.check().is_err())
            && !reasons.contains(&Reason::Option(option.name.clone()))
        {
            reasons.push(Reason::Option(option.name.clone()));
        }
    }
    // a refused option is already a reason: kept, the generator's own check would refuse it again in other words
    held.raw
        .retain(|option| !reasons.contains(&Reason::Option(option.name.clone())));
}

/// Sets the field of `held` that has a control of its own for the option `name`, when `value` is one it can hold.
fn named(held: &mut DefcfgOptions, name: &str, value: &str) -> bool {
    let flag = match value {
        "yes" | "true" => Some(true),
        "no" | "false" => Some(false),
        _ => None,
    };
    match (name, flag) {
        ("linux-continue-if-no-devs-found", Some(f)) => held.continue_if_no_devs_found = f,
        ("block-unmapped-keys", Some(f)) => held.block_unmapped_keys = f,
        ("allow-hardware-repeat", Some(f)) => held.drop_hardware_repeat = !f,
        ("rapid-event-delay", _) => match value.parse() {
            Ok(n) => held.rapid_event_delay = n,
            Err(_) => return false,
        },
        ("linux-device-detect-mode", _) => {
            let found = DetectMode::ALL
                .into_iter()
                .find(|mode| mode.kanata_name() == value);
            match found {
                Some(mode) => held.device_detect_mode = Some(mode),
                None => return false,
            }
        }
        ("linux-x11-repeat-delay-rate", _) => match x11_rate(value) {
            Some(rate) => held.x11_repeat = Some(rate),
            None => return false,
        },
        _ => return false,
    }
    true
}

/// `linux-x11-repeat-delay-rate`'s value, `delay,rate`.
fn x11_rate(value: &str) -> Option<RepeatRate> {
    let (delay, rate) = value.trim_matches('"').split_once(',')?;
    Some(RepeatRate {
        delay: delay.trim().parse().ok()?,
        rate: rate.trim().parse().ok()?,
    })
}
