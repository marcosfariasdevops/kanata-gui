//! What the compiled config cannot say about a tap-hold: `tap-hold-opposite-hand` and its `-release` form compile to a
//! custom handler that no field tells from another custom tap-hold, so the text is read for them (ADR 0030). Only the
//! forms the model holds are found: the key's own cell or an alias of it, with no option but `tap-repress-timeout` and
//! `require-prior-idle`. Any other form of the key is left to be refused as the compiled action says.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kanata_gui_core::preset::TapHoldVariant;
use kanata_parser::cfg::sexpr::{SExpr, TopLevel};
use kanata_parser::keys::{OsCode, str_to_oscode};

/// The keys of the left hand and of the right hand, by evdev code.
pub type Split = (BTreeSet<u16>, BTreeSet<u16>);

/// What the text says about the opposite-hand tap-holds.
pub struct Hands {
    /// The variant of the tap-hold on a key, by the layer's name and the key's code.
    pub variants: BTreeMap<(String, u16), TapHoldVariant>,
    /// The keys the text names: those of its `defsrc` and of its `deflayermap`s.
    pub named: BTreeSet<u16>,
    /// The text's own `defhands`, when it has one that names only keys kanata knows.
    pub split: Option<Split>,
}

/// How many aliases deep a cell is followed.
const ALIAS_DEPTH: usize = 8;

fn atom(expr: &SExpr) -> Option<&str> {
    match expr {
        SExpr::Atom(a) => Some(a.t.as_str()),
        SExpr::List(_) => None,
    }
}

fn list(expr: &SExpr) -> Option<&[SExpr]> {
    match expr {
        SExpr::List(l) => Some(l.t.as_slice()),
        SExpr::Atom(_) => None,
    }
}

fn code_of(expr: &SExpr) -> Option<u16> {
    atom(expr).and_then(str_to_oscode).map(OsCode::as_u16)
}

/// The forms of the text that the compiled config does not give back.
pub fn read(tops: &[TopLevel]) -> Hands {
    let mut aliases: HashMap<&str, &SExpr> = HashMap::new();
    let mut sources: Vec<Option<u16>> = Vec::new();
    for top in tops {
        match top.t.split_first() {
            Some((head, rest)) if atom(head) == Some("defalias") => {
                for pair in rest.chunks(2) {
                    if let (Some(name), Some(expr)) = (pair.first().and_then(atom), pair.get(1)) {
                        aliases.insert(name, expr);
                    }
                }
            }
            Some((head, rest)) if atom(head) == Some("defsrc") && sources.is_empty() => {
                sources = rest.iter().map(code_of).collect();
            }
            _ => {}
        }
    }
    let mut variants = BTreeMap::new();
    let mut named: BTreeSet<u16> = sources.iter().flatten().copied().collect();
    for top in tops {
        let Some((head, rest)) = top.t.split_first() else {
            continue;
        };
        let Some((name, cells)) = rest.split_first() else {
            continue;
        };
        let layer = match name {
            SExpr::Atom(a) => a.t.clone(),
            SExpr::List(l) => match l.t.first().and_then(atom) {
                Some(first) => first.to_owned(),
                None => continue,
            },
        };
        match atom(head) {
            Some("deflayer") => {
                for (code, cell) in sources.iter().zip(cells) {
                    note(&mut variants, &layer, *code, cell, &aliases);
                }
            }
            Some("deflayermap") => {
                for pair in cells.chunks(2) {
                    if let (Some(key), Some(cell)) = (pair.first(), pair.get(1)) {
                        named.extend(code_of(key));
                        note(&mut variants, &layer, code_of(key), cell, &aliases);
                    }
                }
            }
            _ => {}
        }
    }
    Hands {
        variants,
        named,
        split: split(tops),
    }
}

fn note(
    variants: &mut BTreeMap<(String, u16), TapHoldVariant>,
    layer: &str,
    code: Option<u16>,
    cell: &SExpr,
    aliases: &HashMap<&str, &SExpr>,
) {
    if let (Some(code), Some(variant)) = (code, variant_of(cell, aliases)) {
        variants.insert((layer.to_owned(), code), variant);
    }
}

/// The opposite-hand variant a cell is, itself or through aliases, when its options are all the model has.
fn variant_of(cell: &SExpr, aliases: &HashMap<&str, &SExpr>) -> Option<TapHoldVariant> {
    let mut expr = cell;
    for _ in 0..ALIAS_DEPTH {
        let Some(name) = atom(expr).and_then(|a| a.strip_prefix('@')) else {
            break;
        };
        expr = *aliases.get(name)?;
    }
    let (head, params) = list(expr)?.split_first()?;
    let variant = match atom(head)? {
        "tap-hold-opposite-hand" => TapHoldVariant::TapHoldOppositeHand,
        "tap-hold-opposite-hand-release" => TapHoldVariant::TapHoldOppositeHandRelease,
        _ => return None,
    };
    let options = params.get(3..)?;
    options
        .iter()
        .all(|option| {
            matches!(
                list(option).and_then(<[SExpr]>::first).and_then(atom),
                Some("tap-repress-timeout" | "require-prior-idle")
            )
        })
        .then_some(variant)
}

/// The `defhands` of a list of top-level forms.
pub fn split(tops: &[TopLevel]) -> Option<Split> {
    let (_, groups) = tops
        .iter()
        .filter_map(|top| top.t.split_first())
        .find(|(head, _)| atom(head) == Some("defhands"))?;
    let (mut left, mut right) = (BTreeSet::new(), BTreeSet::new());
    for group in groups {
        let (hand, keys) = list(group)?.split_first()?;
        let side = match atom(hand)? {
            "left" => &mut left,
            "right" => &mut right,
            _ => return None,
        };
        for key in keys {
            side.insert(code_of(key)?);
        }
    }
    Some((left, right))
}
