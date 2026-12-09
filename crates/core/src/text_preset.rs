//! Text presets (#29): kanata configs the user writes, stored as `.kbd` text in the preset store.
//!
//! The text is the user's and untrusted. It is never read by the app beyond what this module does (a scan for the words
//! that need a kanata built with `cmd`); `kanata --check` on a file staged where the unit would read it is the
//! judge ([ADR 0003](../../../docs/adr/0003-drive-kanata.md)), and kanata alone runs it. The bundled kanata is built
//! without `cmd` ([ADR 0015](../../../docs/adr/0015-packaging.md)): a text that uses it runs only with a kanata of the
//! user's own, so it is flagged before it is run.

/// The text a new text preset starts with: one layer that passes the caps lock key through.
pub const STARTER: &str = "(defsrc caps)\n(deflayer base caps)\n";

/// The most a text preset can hold: far more than a config needs, so a file of another kind cannot fill the editor.
pub const MAX_BYTES: usize = 1 << 20;

/// What a text uses that only a kanata built with `cmd` accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Danger {
    /// The `danger-enable-cmd` option, which lets the config run programs.
    EnableCmd,
    /// An action that runs a program: `cmd` and its variants.
    Cmd,
}

impl Danger {
    /// The word of the config, which is kanata's and is shown as it is.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::EnableCmd => "danger-enable-cmd",
            Self::Cmd => "cmd",
        }
    }
}

/// The actions that run a program, as kanata names them (`parser/src/cfg/list_actions.rs`, `parser/src/cfg/switch.rs`).
const CMD_WORDS: [&str; 6] = [
    "cmd",
    "cmd-log",
    "cmd-output-keys",
    "cmd-exit",
    "clipboard-cmd-set",
    "clipboard-save-cmd-set",
];

/// Where a word of kanata's reader ends: whitespace, a parenthesis or a quote.
const fn is_start(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'"') || b.is_ascii_whitespace()
}

/// The index after the first `needle` at or after `from`, or the end when there is none.
fn after(bytes: &[u8], from: usize, needle: &[u8]) -> usize {
    bytes
        .get(from..)
        .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
        .map_or(bytes.len(), |n| from + n + needle.len())
}

/// The index after the first byte `stop` takes at or after `from`, or the end when there is none.
fn after_byte(bytes: &[u8], from: usize, stop: impl Fn(u8) -> bool) -> usize {
    bytes
        .get(from..)
        .and_then(|rest| rest.iter().position(|&b| stop(b)))
        .map_or(bytes.len(), |n| from + n + 1)
}

/// The words of `text` as kanata's reader (`parser/src/cfg/sexpr.rs` at the pinned tag) splits it, leaving out what it
/// ignores: a word starts at a byte that is not whitespace, a parenthesis or a quote, and ends before the next of those.
/// A string runs to the next quote or the end of the line, with no escapes; `r#"…"#` is a raw string; `;;` at the start of
/// a word begins a comment to the end of the line, and `#|` at the start of a word one to the first `|#` (they do not
/// nest). Inside a word those marks are plain characters.
fn words(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = bytes.get(at..).unwrap_or_default();
        let first = rest.first().copied().unwrap_or_default();
        if first == b'"' {
            at = after_byte(bytes, at + 1, |b| b == b'"' || b == b'\n');
        } else if is_start(first) {
            // an opening parenthesis is a token of its own, which `includes` needs; it is no word of the lists
            if first == b'(' {
                found.extend(text.get(at..=at));
            }
            at += 1;
        } else if rest.starts_with(b";;") {
            at = after_byte(bytes, at, |b| b == b'\n');
        } else if rest.starts_with(b"r#\"") {
            at = after(bytes, at + 3, b"\"#");
        } else if rest.starts_with(b"#|") {
            at = after(bytes, at + 2, b"|#");
        } else {
            let start = at;
            while bytes.get(at).is_some_and(|&b| !is_start(b)) {
                at += 1;
            }
            found.extend(text.get(start..at));
        }
    }
    found
}

/// What `text` uses that needs a kanata built with `cmd`, each once, in a fixed order. It reads the words as kanata's
/// reader does, so what kanata would read as a comment or a string is not taken for a word, and what it would read as a
/// word is.
#[must_use]
pub fn dangers(text: &str) -> Vec<Danger> {
    let mut found: Vec<Danger> = words(text)
        .into_iter()
        .filter_map(|word| match word {
            "danger-enable-cmd" => Some(Danger::EnableCmd),
            word if CMD_WORDS.contains(&word) => Some(Danger::Cmd),
            _ => None,
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Whether `text` has kanata's `include` action: the word `include` right after an opening parenthesis, with only
/// whitespace and comments between, read as [`dangers`] reads. An `(include other.kbd)` pulls in a file by a path that is
/// relative to where the config is run, which the imported file's neighbours are not (#66). The word elsewhere
/// (`(defalias include a)`, `(deflayer include …)`) is a name and not refused. A best-effort scan: kanata alone decides
/// what the text means, and `--check` is the backstop.
#[must_use]
pub fn includes(text: &str) -> bool {
    words(text)
        .windows(2)
        .any(|pair| matches!(pair, ["(", "include"]))
}

#[cfg(test)]
mod tests;
