//! What of a config's `defcfg` decides between a reload and a restart (ADR 0003, "Reload or restart").
//!
//! kanata's live reload does not read the options that build the input and output devices. This reads just those out
//! of a config's text, to compare the running config's with the new one's. It is not a parser of the config language
//! (the app never reimplements that): it splits the text into parentheses, atoms and strings, skips comments, and reads
//! the pairs of the first top-level `defcfg`.

use std::collections::{BTreeMap, BTreeSet};

/// The device and output options of ADR 0003's list, with their values as written (a list's items joined by a space).
pub type DeviceOptions = BTreeMap<String, String>;

/// Whether kanata reads the option only at startup (ADR 0003): `linux-dev*` (which covers `linux-device-detect-mode`),
/// `linux-output-device-*`, `linux-continue-if-no-devs-found`, `linux-use-trackpoint-property` and
/// `allow-hardware-repeat`.
fn is_device_option(name: &str) -> bool {
    name.starts_with("linux-dev")
        || name.starts_with("linux-output-device-")
        || matches!(
            name,
            "linux-continue-if-no-devs-found"
                | "linux-use-trackpoint-property"
                | "allow-hardware-repeat"
        )
}

#[derive(Debug, PartialEq)]
enum Token {
    Open,
    Close,
    Atom(String),
}

/// Splits `text` into tokens as kanata's lexer does (parser/src/cfg/sexpr.rs): `;;` comments to the end of the line and
/// `#| |#` comments are skipped, a `"string"` is one atom that ends at the next quote (there are no escapes) and a raw
/// string `r#"..."#` one that ends at the next `"#`. A device name the app writes (#31) is either, so the two must read
/// as kanata reads them for a changed name to be seen as changed.
fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '(' => {
                out.push(Token::Open);
                i += 1;
            }
            ')' => {
                out.push(Token::Close);
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            ';' if chars.get(i + 1) == Some(&';') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '#' if chars.get(i + 1) == Some(&'|') => {
                i += 2;
                while i < chars.len() && !(chars[i] == '|' && chars.get(i + 1) == Some(&'#')) {
                    i += 1;
                }
                i += 2;
            }
            '"' => {
                let mut atom = String::new();
                i += 1;
                while i < chars.len() && chars[i] != '"' && chars[i] != '\n' {
                    atom.push(chars[i]);
                    i += 1;
                }
                i += 1;
                out.push(Token::Atom(atom));
            }
            'r' if chars.get(i + 1) == Some(&'#') && chars.get(i + 2) == Some(&'"') => {
                let mut atom = String::new();
                i += 3;
                while i < chars.len() && !(chars[i] == '"' && chars.get(i + 1) == Some(&'#')) {
                    atom.push(chars[i]);
                    i += 1;
                }
                i += 2;
                out.push(Token::Atom(atom));
            }
            _ => {
                let start = i;
                while i < chars.len()
                    && !chars[i].is_ascii_whitespace()
                    && !matches!(chars[i], '(' | ')' | '"')
                {
                    i += 1;
                }
                out.push(Token::Atom(chars[start..i].iter().collect()));
            }
        }
    }
    out
}

/// A list item as it is joined with the others: one that holds a space, a quote or a parenthesis, or nothing, in quotes,
/// so that two names are not one name with a space in it.
fn list_item(atom: &str) -> String {
    if atom.is_empty()
        || atom.contains(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '(' | ')'))
    {
        format!("{atom:?}")
    } else {
        atom.to_owned()
    }
}

/// An item of a `defcfg`: an atom, or a list with its atoms (nested lists flattened).
enum Item {
    Atom(String),
    List(Vec<String>),
}

/// The items of the first top-level `defcfg` of `text`; empty when it has none.
fn defcfg_items(text: &str) -> Vec<Item> {
    let tokens = tokens(text);
    let mut depth = 0_usize;
    let mut start = None;
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::Open => {
                if depth == 0 && tokens.get(i + 1) == Some(&Token::Atom("defcfg".to_owned())) {
                    start = Some(i + 2);
                    break;
                }
                depth += 1;
            }
            Token::Close => depth = depth.saturating_sub(1),
            Token::Atom(_) => {}
        }
    }
    let Some(start) = start else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let mut list: Option<(usize, Vec<String>)> = None;
    for token in tokens.get(start..).unwrap_or_default() {
        match (token, &mut list) {
            (Token::Open, None) => list = Some((1, Vec::new())),
            (Token::Open, Some((n, _))) => *n += 1,
            (Token::Atom(a), None) => items.push(Item::Atom(a.clone())),
            (Token::Atom(a), Some((_, atoms))) => atoms.push(a.clone()),
            (Token::Close, Some((n, atoms))) => {
                *n -= 1;
                if *n == 0 {
                    items.push(Item::List(std::mem::take(atoms)));
                    list = None;
                }
            }
            (Token::Close, None) => break,
        }
    }
    items
}

/// The device options `text` sets in its `defcfg`; empty when it has none or no `defcfg`.
#[must_use]
pub fn device_options(text: &str) -> DeviceOptions {
    let items: Vec<String> = defcfg_items(text)
        .into_iter()
        .map(|item| match item {
            Item::Atom(a) => a,
            // a list flattened to its atoms joined by a space
            Item::List(atoms) => atoms
                .iter()
                .map(String::as_str)
                .map(list_item)
                .collect::<Vec<_>>()
                .join(" "),
        })
        .collect();
    items
        .chunks(2)
        .filter(|pair| is_device_option(&pair[0]))
        .map(|pair| (pair[0].clone(), pair.get(1).cloned().unwrap_or_default()))
        .collect()
}

/// The names a config's `defcfg` sets as `option` (`linux-dev-names-include` or `-exclude`), as kanata reads them; `None`
/// when it does not set it.
fn names(text: &str, option: &str) -> Option<BTreeSet<String>> {
    let items = defcfg_items(text);
    items.chunks(2).find_map(|pair| match pair {
        [Item::Atom(key), Item::List(atoms)] if key == option => {
            Some(atoms.iter().cloned().collect())
        }
        [Item::Atom(key), Item::Atom(atom)] if key == option => Some([atom.clone()].into()),
        _ => None,
    })
}

/// A keyboard that two of the configs would read: the first name found that one config includes and another includes
/// too, or that a config reading every keyboard (no include list) does not exclude (ADR 0029, "Devices"). Two configs
/// with no include list both read every keyboard that neither excludes, which is reported as the empty name. `None` when
/// every keyboard is read by one config at most.
#[must_use]
pub fn device_clash<'a>(configs: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut includes: Vec<BTreeSet<String>> = Vec::new();
    let mut excludes: Vec<BTreeSet<String>> = Vec::new();
    for text in configs {
        match names(text, "linux-dev-names-include") {
            Some(list) => includes.push(list),
            None => excludes.push(names(text, "linux-dev-names-exclude").unwrap_or_default()),
        }
    }
    if excludes.len() > 1 {
        return Some(String::new());
    }
    for (at, list) in includes.iter().enumerate() {
        for name in list {
            let twice = includes
                .iter()
                .skip(at + 1)
                .any(|other| other.contains(name));
            if twice || excludes.iter().any(|excluded| !excluded.contains(name)) {
                return Some(name.clone());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `process-unmapped-keys` is no device option: kanata's live reload parses it again (`do_live_reload` replaces the
    /// layout and the mapped keys), so the app's two `defcfg`s (`kbd::DEFCFG` and `kbd::DEFCFG_PRESS`, #33) differ by
    /// a value a reload takes and a change from one to the other is no restart.
    #[test]
    fn process_unmapped_keys_is_read_on_a_reload_and_is_no_device_option() {
        assert_eq!(
            device_options(crate::kbd::DEFCFG),
            device_options(crate::kbd::DEFCFG_PRESS)
        );
        assert!(device_options(crate::kbd::DEFCFG_PRESS).is_empty());
    }

    #[test]
    fn reads_the_device_options_and_only_those() {
        let text = "(defcfg\n  process-unmapped-keys no\n  linux-dev (/dev/input/a /dev/input/b)\n  allow-hardware-repeat no\n  linux-output-device-name \"my kbd\"\n)\n(defsrc a)\n(deflayer x a)";
        let got = device_options(text);
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got["linux-dev"], "/dev/input/a /dev/input/b");
        assert_eq!(got["allow-hardware-repeat"], "no");
        assert_eq!(got["linux-output-device-name"], "my kbd");
    }

    #[test]
    fn comments_and_a_second_form_named_defcfg_do_not_count() {
        let text = ";; (defcfg linux-dev x)\n#| (defcfg linux-dev y) |#\n(defalias (defcfg) z)\n(defcfg linux-device-detect-mode any)";
        let got = device_options(text);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got["linux-device-detect-mode"], "any");
    }

    /// The names of the keyboards to leave alone (#31) are a device option, read as kanata reads the strings that hold
    /// them: a change of one name, or of how the names split, is a change.
    #[test]
    fn the_excluded_keyboards_are_read_as_kanata_reads_them() {
        use crate::kbd::defcfg;
        let excluded = |names: &[&str]| {
            let set = names.iter().map(|n| (*n).to_owned()).collect();
            device_options(&defcfg(false, &set).unwrap())
                .get("linux-dev-names-exclude")
                .cloned()
        };
        assert_eq!(excluded(&[]), None);
        let one = excluded(&["a b"]);
        assert_ne!(one, excluded(&["a", "b"]));
        assert_ne!(one, excluded(&["a b", "c"]));
        assert_ne!(one, excluded(&["a  b"]));
        // a raw string, a backslash, a lone quote at the end and the characters of the other forms
        for names in [
            &["Das \"K\" 4"][..],
            &["back\\", "slash"],
            &["ends\""],
            &["x;; y", "#| z", "(w)"],
            &["r#\"x"],
        ] {
            let got = excluded(names).unwrap();
            let again = excluded(names).unwrap();
            assert_eq!(got, again);
            // the rest of the file is read as it was: a name does not end the defcfg early
            let set = names.iter().map(|n| (*n).to_owned()).collect();
            let text = defcfg(false, &set).unwrap() + "(defsrc a)\n(deflayer x a)\n";
            assert_eq!(device_options(&text).len(), 1, "{names:?}: {text}");
        }
        assert_ne!(excluded(&["x\\"]), excluded(&["x"]));
    }

    /// kanata's lexer splits atoms at ASCII whitespace only: a no-break space is part of a name.
    #[test]
    fn a_no_break_space_is_part_of_an_unquoted_atom() {
        let text = "(defcfg linux-dev-names-exclude (a\u{a0}b c))";
        let got = device_options(text);
        assert_eq!(got.len(), 1);
        let one = got.get("linux-dev-names-exclude").unwrap();
        // two names, `a<nbsp>b` and `c`, not three
        let split = device_options("(defcfg linux-dev-names-exclude (a b c))");
        assert_ne!(one, split.get("linux-dev-names-exclude").unwrap());
        assert_eq!(
            device_options("(defcfg linux-dev-names-exclude (a\u{a0}b c))"),
            got
        );
    }

    #[test]
    fn no_defcfg_is_no_options() {
        assert!(device_options("(defsrc a)").is_empty());
        assert!(device_options("").is_empty());
    }

    /// ADR 0029: one keyboard in two include lists, or included by one config and not excluded by one that reads every
    /// keyboard, is a clash; a quoted name reads as kanata reads it.
    #[test]
    fn a_keyboard_two_configs_read_is_found() {
        let include = |name: &str| format!("(defcfg linux-dev-names-include (\"{name}\"))");
        let exclude = |names: &str| format!("(defcfg linux-dev-names-exclude ({names}))");
        let k2 = include("Keychron K2");
        let mx = include("MX Keys");
        let both = exclude("\"Keychron K2\" \"MX Keys\"");
        let only_k2 = exclude("\"Keychron K2\"");
        assert_eq!(
            device_clash([k2.as_str(), mx.as_str(), both.as_str()]),
            None
        );
        assert_eq!(
            device_clash([k2.as_str(), mx.as_str(), only_k2.as_str()]),
            Some("MX Keys".to_owned())
        );
        assert_eq!(
            device_clash([k2.as_str(), k2.as_str(), both.as_str()]),
            Some("Keychron K2".to_owned())
        );
        // a config with no defcfg reads every keyboard
        assert_eq!(
            device_clash([k2.as_str(), "(defsrc a)"]),
            Some("Keychron K2".to_owned())
        );
        assert_eq!(device_clash(["(defsrc a)"]), None);
        // two configs that read every keyboard
        assert_eq!(
            device_clash(["(defsrc a)", both.as_str()]),
            Some(String::new())
        );
        assert_eq!(
            device_clash([
                "(defcfg linux-dev-names-include (r#\"Das \"K\" 4\"#))",
                "(defcfg linux-dev-names-exclude (r#\"Das \"K\" 4\"#))"
            ]),
            None
        );
    }
}
