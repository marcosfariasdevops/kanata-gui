//! The words the user reads, in one gettext catalog translated once (ADR 0011).
//!
//! A frontend names what it shows with a [`Message`], a variant that carries its values, and gets it finished from
//! [`show`]: translated into the language picked at start-up ([`init`]), its plural form chosen, its named placeholders
//! filled after translation, and its role and mnemonic reported for the frontend's adapter. [`english`] gives the words as
//! the code writes them, with no catalog: what `Display` of an error prints for a log. Nothing here needs a toolkit.

mod message;
mod reader;
#[cfg(test)]
mod tests;

pub use message::Message;
pub use reader::init;

use std::ops::Range;

/// The gettext domain: the name of the catalog file.
pub const DOMAIN: &str = "kanata-gui";

/// What a message is on screen, which decides its form in each frontend: the adapter writes the mnemonic, the colon and
/// the capitalization a toolkit's guidelines ask of the role. Read from the first word of the message's context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A window or page title (`@title`, `@title:window`).
    Title,
    /// A heading inside a page (`@title:group`, `@title:column`, `@title:tab`).
    Heading,
    /// `@action`, `@action:button`.
    Button,
    /// `@action:inmenu`.
    MenuItem,
    /// The label of a field (`@label:` and a cue).
    FormLabel,
    /// A checkbox or a switch (`@option:check`, `@option:switch`, `@option:radio`).
    Option,
    /// `@info:placeholder`.
    Placeholder,
    /// `@info:tooltip`.
    Tooltip,
    /// `@title:notification`.
    NotificationTitle,
    /// A description, a status, an error, a body, the name of a thing (`@info`, `@label`, `@item`).
    Sentence,
}

impl Role {
    /// The role a context's first word names; `None` for one it does not (a test holds every message to one).
    #[must_use]
    pub fn of_context(context: &str) -> Option<Self> {
        let tag = context.split_whitespace().next().unwrap_or_default();
        let (kind, cue) = tag.split_once(':').map_or((tag, ""), |(k, c)| (k, c));
        Some(match (kind, cue) {
            ("@title", "" | "window") => Self::Title,
            ("@title", "group" | "column" | "tab") => Self::Heading,
            ("@title", "notification") => Self::NotificationTitle,
            ("@action", "" | "button") => Self::Button,
            ("@action", "inmenu") => Self::MenuItem,
            ("@info", "placeholder") => Self::Placeholder,
            ("@info", "tooltip") => Self::Tooltip,
            ("@label", "") | ("@info" | "@item", _) => Self::Sentence,
            ("@label", _) => Self::FormLabel,
            ("@option", "check" | "switch" | "radio") => Self::Option,
            _ => return None,
        })
    }

    /// Whether a message of this role marks a mnemonic with `_`; in any other role `_` is a plain character.
    #[must_use]
    pub const fn takes_mnemonic(self) -> bool {
        matches!(
            self,
            Self::Button | Self::MenuItem | Self::FormLabel | Self::Option
        )
    }
}

/// A message, finished: the text to show as plain text, its role, and where its mnemonic is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// With its placeholders filled and the mnemonic mark taken out.
    pub text: String,
    pub role: Role,
    /// The index, in characters of `text`, of the letter the mnemonic is on.
    pub mnemonic: Option<usize>,
    /// Whether a catalog gave it; untranslated, it is the English it is written in, the only text the adapter may
    /// change the capitalization of.
    pub translated: bool,
    /// Whether it names an action that asks for more before it acts, which an adapter marks with the language's
    /// ellipsis ([`Message::Ellipsis`]) where its guidelines put one.
    pub asks: bool,
    /// Where, in characters of `text`, the values that filled its placeholders are (a name, a count, a path): not the
    /// message's own words, so [`Shown::title_case`] leaves them as they are.
    pub filled: Vec<Range<usize>>,
}

impl Shown {
    /// The English text in title capitalization ([`title_case`]); a word that holds a filled value keeps its capitals.
    #[must_use]
    pub fn title_case(&self) -> String {
        title_case_except(&self.text, &self.filled)
    }
}

/// A message's words as the code writes them, before translation: what [`tr`] and [`trn`] make, and what
/// `scripts/i18n/extract.sh` reads from the source as `msgctxt`, `msgid` and `msgid_plural`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub context: &'static str,
    pub id: &'static str,
    /// The plural id and the count that picks the form.
    pub plural: Option<(&'static str, u32)>,
    /// The values of the placeholders, by name; each is inserted as it is.
    pub values: Vec<(&'static str, String)>,
    /// Whether it names an action that asks for more before it acts ([`Entry::asks`]).
    pub asks: bool,
}

/// A message without a plural. The context is the role and what the words stand for.
#[must_use]
pub const fn tr(context: &'static str, id: &'static str) -> Entry {
    Entry {
        context,
        id,
        plural: None,
        values: Vec::new(),
        asks: false,
    }
}

/// A message with a plural form picked by `count`, which also fills `{count}`.
#[must_use]
pub fn trn(
    context: &'static str,
    singular: &'static str,
    plural: &'static str,
    count: u32,
) -> Entry {
    Entry {
        context,
        id: singular,
        plural: Some((plural, count)),
        values: vec![("count", count.to_string())],
        asks: false,
    }
}

impl Entry {
    /// Fills the placeholder `{name}` with `value`, inserted as it is.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: &impl ToString) -> Self {
        self.values.push((name, value.to_string()));
        self
    }

    /// The English form for the count.
    fn english(&self) -> &'static str {
        match self.plural {
            Some((other, n)) if n != 1 => other,
            _ => self.id,
        }
    }

    /// The names of the placeholders its English uses, in both forms.
    fn names(&self) -> Vec<String> {
        let mut names = placeholders(self.id);
        for name in self
            .plural
            .map_or_else(Vec::new, |(other, _)| placeholders(other))
        {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Whether a translation can stand for it: it uses only the message's placeholders and keeps each of them (a
    /// plural form may leave out `{count}`), and keeps the mnemonic where the English has one.
    fn fits(&self, translation: &str, role: Role) -> bool {
        let names = self.names();
        let used = placeholders(translation);
        let kept = names
            .iter()
            .all(|name| used.contains(name) || (self.plural.is_some() && name == "count"));
        let mnemonic = !role.takes_mnemonic()
            || render(self.id, &[], true).1.is_none()
            || render(translation, &[], true).1.is_some();
        kept && used.iter().all(|name| names.contains(name)) && mnemonic
    }
}

/// The names in a message's placeholders, in order, each once. `{{` and `}}` are literal braces.
#[must_use]
pub fn placeholders(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let (_, tail) = rest.split_at(at);
        if tail.starts_with("{{") || tail.starts_with("}}") {
            rest = tail.get(2..).unwrap_or_default();
        } else if let Some(stripped) = tail.strip_prefix('{')
            && let Some(end) = stripped.find('}')
            && let Some(name) = stripped.get(..end)
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
            rest = stripped.get(end + 1..).unwrap_or_default();
        } else {
            rest = tail.get(1..).unwrap_or_default();
        }
    }
    names
}

/// Fills the placeholders of `template` and, where `mnemonic` is set, takes out the mark: `_` before a letter marks it
/// and `__` is a literal `_`. A value is inserted as it is and never read again. Gives the text, the index, in
/// characters, of the mnemonic's letter, and where the values went.
fn render(
    template: &str,
    values: &[(&'static str, String)],
    mnemonic: bool,
) -> (String, Option<usize>, Vec<Range<usize>>) {
    let mut out = String::with_capacity(template.len());
    let mut chars = 0;
    let mut at = None;
    let mut filled = Vec::new();
    let mut rest = template;
    while let Some(c) = rest.chars().next() {
        let tail = rest.get(c.len_utf8()..).unwrap_or_default();
        let next = tail.chars().next();
        let (piece, skip): (Option<&str>, usize) = match (c, next) {
            ('{', Some('{')) => (Some("{"), 2),
            ('}', Some('}')) => (Some("}"), 2),
            ('_', Some('_')) if mnemonic => (Some("_"), 2),
            ('_', Some(letter)) if mnemonic && at.is_none() && letter.is_alphanumeric() => {
                at = Some(chars);
                (None, 1)
            }
            ('{', _) => {
                let value = tail.find('}').and_then(|end| {
                    let name = tail.get(..end)?;
                    let (_, value) = values.iter().find(|(n, _)| *n == name)?;
                    Some((value.as_str(), end + 2))
                });
                match value {
                    Some((value, len)) => {
                        filled.push(chars..chars + value.chars().count());
                        (Some(value), len)
                    }
                    None => (Some("{"), 1),
                }
            }
            _ => (None, 0),
        };
        match (piece, skip) {
            (Some(piece), skip) => {
                out.push_str(piece);
                chars += piece.chars().count();
                rest = rest.get(skip..).unwrap_or_default();
            }
            (None, 1) => rest = tail,
            (None, _) => {
                out.push(c);
                chars += 1;
                rest = tail;
            }
        }
    }
    (out, at, filled)
}

/// The message, finished in the language picked by [`init`]; the English it is written in where the catalog lacks it.
#[must_use]
pub fn show(message: &Message) -> Shown {
    let entry = message.entry();
    let role = Role::of_context(entry.context).unwrap_or(Role::Sentence);
    let english = entry.english();
    let translation = Some(reader::lookup(&entry)).filter(|t| t != english && entry.fits(t, role));
    let (text, mnemonic, filled) = render(
        translation.as_deref().unwrap_or(english),
        &entry.values,
        role.takes_mnemonic(),
    );
    Shown {
        text,
        role,
        mnemonic,
        translated: translation.is_some(),
        asks: entry.asks,
        filled,
    }
}

/// The message in the English it is written in, with its mnemonic mark taken out: what a log prints.
#[must_use]
pub fn english(message: &Message) -> String {
    let entry = message.entry();
    let role = Role::of_context(entry.context).unwrap_or(Role::Sentence);
    render(entry.english(), &entry.values, role.takes_mnemonic()).0
}

/// Words that stay lower case in a title, unless first or last.
const MINOR_WORDS: [&str; 17] = [
    "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "into", "of", "on", "or",
    "the", "to", "with",
];

/// English title capitalization: every word starts with a capital but the minor ones in the middle. The only place
/// title capitalization is made, and only for English ([`Shown::translated`] is false).
#[must_use]
pub fn title_case(text: &str) -> String {
    title_case_except(text, &[])
}

fn title_case_except(text: &str, keep: &[Range<usize>]) -> String {
    let words: Vec<(usize, &str)> = {
        let mut at = 0;
        text.split(' ')
            .map(|word| {
                let start = at;
                at += word.chars().count() + 1;
                (start, word)
            })
            .collect()
    };
    let last = words.len().saturating_sub(1);
    words
        .iter()
        .enumerate()
        .map(|(index, (start, word))| {
            let end = start + word.chars().count();
            let filled = keep.iter().any(|r| r.start < end && *start < r.end);
            let minor = index != 0 && index != last && MINOR_WORDS.contains(word);
            let mut chars = word.chars();
            match chars.next() {
                Some(first) if !filled && !minor => {
                    first.to_uppercase().chain(chars).collect::<String>()
                }
                _ => (*word).to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
