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

/// `text` with its comments (`;;` to the end of the line, `#| … |#`) and strings replaced by a space.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ';' if chars.peek() == Some(&';') => {
                while chars.next_if(|&n| n != '\n').is_some() {}
                out.push(' ');
            }
            '#' if chars.peek() == Some(&'|') => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '|' && n == '#' {
                        break;
                    }
                    last = n;
                }
                out.push(' ');
            }
            '"' => {
                while let Some(n) = chars.next() {
                    match n {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
                out.push(' ');
            }
            c => out.push(c),
        }
    }
    out
}

/// What `text` uses that needs a kanata built with `cmd`, each once, in a fixed order. Comments and strings are not read; a
/// word is what lies between spaces and parentheses.
#[must_use]
pub fn dangers(text: &str) -> Vec<Danger> {
    let mut found: Vec<Danger> = without_comments(text)
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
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

#[cfg(test)]
mod tests;
