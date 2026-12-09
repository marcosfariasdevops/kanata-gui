//! The first pass (ADR 0030): the top-level forms of the text, read with upstream's own `sexpr::parse`, and the `defcfg`
//! options the model has no place for.

use std::collections::HashMap;

use kanata_parser::cfg::new_from_str;
use kanata_parser::cfg::sexpr::{self, SExpr};

use crate::reason::Reason;

/// The forms whose meaning the model can hold: what they say is read from the compiled config, not from the form.
const KNOWN: [&str; 7] = [
    "defcfg",
    "defsrc",
    "deflayer",
    "deflayermap",
    "defalias",
    "defvar",
    "deftemplate",
];

/// The `defcfg` options the model holds, read from the compiled config (`lib.rs`, `settings`); any other option that is set
/// to anything but kanata's default blocks the conversion.
const HELD: [&str; 3] = [
    "process-unmapped-keys",
    "linux-dev-names-exclude",
    "delegate-to-first-layer",
];

/// What the first pass found.
pub struct Scan {
    pub reasons: Vec<Reason>,
    /// The text has an `include`, which no file can satisfy here: the second pass would only fail on it.
    pub includes: bool,
}

/// The reasons of the top-level forms and the options of `text`.
///
/// # Errors
/// kanata's message, when its reader does not take the text.
pub fn scan(text: &str) -> Result<Scan, String> {
    let tops = sexpr::parse(text, "preset").map_err(|e| e.msg)?;
    let mut scan = Scan {
        reasons: Vec::new(),
        includes: false,
    };
    for top in &tops {
        let Some((SExpr::Atom(head), rest)) = top.t.split_first() else {
            continue;
        };
        let name = head.t.as_str();
        if name == "defcfg" {
            options(rest, &mut scan.reasons);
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

/// The options of a `defcfg`, in pairs of a name and a value: each the model does not hold and kanata's default does not
/// cover is a reason.
fn options(pairs: &[SExpr], reasons: &mut Vec<Reason>) {
    for pair in pairs.chunks(2) {
        let (Some(first), Some(last)) = (pair.first(), pair.last()) else {
            continue;
        };
        let SExpr::Atom(name) = first else {
            continue;
        };
        if HELD.contains(&name.t.as_str()) {
            continue;
        }
        let span = first.span();
        let content: &str = &span.file_content;
        let written = content.get(span.start()..last.span().end());
        if !written.is_some_and(is_default) {
            push(reasons, Reason::Option(name.t.clone()));
        }
    }
}

/// Whether kanata reads `option` (a name and its value, as written) as it reads a text without it: asked of the parser
/// itself, so its defaults are not copied here.
fn is_default(option: &str) -> bool {
    let options = |defcfg: &str| {
        new_from_str(
            &format!("{defcfg}(defsrc a)\n(deflayer base a)\n"),
            HashMap::new(),
        )
        .map(|cfg| format!("{:?}", cfg.options))
    };
    match (options(""), options(&format!("(defcfg {option})\n"))) {
        (Ok(plain), Ok(with)) => plain == with,
        _ => false,
    }
}
