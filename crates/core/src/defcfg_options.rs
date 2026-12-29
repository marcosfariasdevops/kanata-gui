//! The `defcfg` options of the preset settings page beyond `process-unmapped-keys` and the keyboards to leave alone
//! (#48): six with a control of their own and a raw list of option and value for anything else.
//!
//! This only holds the values and writes them as `defcfg` lines; whether kanata takes a raw option is for `kanata --check`
//! to say when the config is applied. What this does refuse is an option the generator owns, one that runs programs, and
//! a value that is more than one atom or one balanced list (so that no entry can end the `defcfg` and add to the config).
//! Whether a change of one of these restarts kanata is [`crate::apply`]'s (ADR 0003).

use crate::text::Message;
use serde::{Deserialize, Serialize};

/// The options the generator writes itself: a raw entry of one of these is refused, since the page's own settings
/// decide them (`process-unmapped-keys`, the keyboards) or the generator fixes them.
pub const OWNED: [&str; 6] = [
    "process-unmapped-keys",
    "concurrent-tap-hold",
    "linux-dev",
    "linux-dev-names-include",
    "linux-dev-names-exclude",
    "delegate-to-first-layer",
];

/// The options that have a control of their own, so a raw entry of one is refused: these six on the preset settings
/// page, the chords' idle time (#43) and the leader sequences' timeout and input mode (#70).
pub const NAMED: [&str; 9] = [
    "linux-continue-if-no-devs-found",
    "linux-device-detect-mode",
    "block-unmapped-keys",
    "rapid-event-delay",
    "allow-hardware-repeat",
    "linux-x11-repeat-delay-rate",
    "chords-v2-min-idle",
    "sequence-timeout",
    "sequence-input-mode",
];

/// kanata's `rapid-event-delay` when the config sets none, in milliseconds.
pub const RAPID_EVENT_DELAY: u16 = 5;

/// What `linux-device-detect-mode` grabs when no explicit device is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DetectMode {
    /// Devices that seem to be a keyboard only.
    KeyboardOnly,
    /// Keyboards, and devices that declare both keyboard and mouse functions.
    KeyboardMice,
    /// Every keyboard-like and mouse-like device.
    Any,
}

impl DetectMode {
    /// The modes, in the order the page lists them.
    pub const ALL: [DetectMode; 3] = [
        DetectMode::KeyboardOnly,
        DetectMode::KeyboardMice,
        DetectMode::Any,
    ];

    /// The mode's name in a config.
    #[must_use]
    pub const fn kanata_name(self) -> &'static str {
        match self {
            DetectMode::KeyboardOnly => "keyboard-only",
            DetectMode::KeyboardMice => "keyboard-mice",
            DetectMode::Any => "any",
        }
    }
}

/// `linux-x11-repeat-delay-rate`: kanata runs `xset r rate <delay> <rate>`; both 0 to 65535.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatRate {
    /// How long a key is held before it repeats, in milliseconds.
    pub delay: u16,
    /// Repeats per second.
    pub rate: u16,
}

/// An option and its value as the user wrote them, written into `defcfg` as given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawOption {
    pub name: String,
    pub value: String,
}

/// Why a raw option is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawError {
    /// The generator owns this option.
    Owned(String),
    /// A `danger-*` option, which this app never writes (ADR 0003).
    Danger(String),
    /// The option has a control of its own on the page.
    Named(String),
    /// Not the name of an option: empty, or a character other than a letter, a digit, `-` and `_`.
    Name(String),
    /// The option has no value, or one that is not one atom or one balanced list.
    Value(String),
    /// The option is listed twice.
    Twice(String),
}

impl RawError {
    /// What the user reads (ADR 0011).
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Owned(name) => Message::RawOptionOwned { name: name.clone() },
            Self::Danger(name) => Message::RawOptionDanger { name: name.clone() },
            Self::Named(name) => Message::RawOptionNamed { name: name.clone() },
            Self::Name(name) => Message::RawOptionName { name: name.clone() },
            Self::Value(name) => Message::RawOptionValue { name: name.clone() },
            Self::Twice(name) => Message::RawOptionTwice { name: name.clone() },
        }
    }
}

impl std::fmt::Display for RawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Owned(n) => write!(f, "defcfg option {n:?} is written by the generator"),
            Self::Danger(n) => write!(f, "defcfg option {n:?} is never written"),
            Self::Named(n) => write!(f, "defcfg option {n:?} has a setting of its own"),
            Self::Name(n) => write!(f, "{n:?} is not a defcfg option name"),
            Self::Value(n) => write!(f, "the value of defcfg option {n:?} is not one value"),
            Self::Twice(n) => write!(f, "defcfg option {n:?} is listed twice"),
        }
    }
}

impl std::error::Error for RawError {}

impl RawOption {
    /// Checks the option alone: its name and its value.
    ///
    /// # Errors
    /// [`RawError`] for a name that is owned, dangerous, named on the page or not a name, and a value that is not one
    /// atom or one balanced list.
    pub fn check(&self) -> Result<(), RawError> {
        let name = self.name.as_str();
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(RawError::Name(self.name.clone()));
        }
        if name.starts_with("danger-") {
            return Err(RawError::Danger(self.name.clone()));
        }
        if OWNED.contains(&name) {
            return Err(RawError::Owned(self.name.clone()));
        }
        if NAMED.contains(&name) {
            return Err(RawError::Named(self.name.clone()));
        }
        if !is_one_item(&self.value) {
            return Err(RawError::Value(self.name.clone()));
        }
        Ok(())
    }

    /// The `defcfg` line of the option, without its indent.
    #[must_use]
    pub fn line(&self) -> String {
        format!("{} {}", self.name, self.value.trim())
    }
}

/// The index after the string that starts at `at`, `"..."` (no escapes) or `r#"..."#`; `None` when it is not closed.
fn string_end(chars: &[char], at: usize) -> Option<usize> {
    if chars[at] == '"' {
        chars[at + 1..]
            .iter()
            .position(|c| *c == '"')
            .map(|end| at + end + 2)
    } else {
        (at + 3..chars.len())
            .find(|j| chars[*j] == '"' && chars.get(j + 1) == Some(&'#'))
            .map(|j| j + 2)
    }
}

/// The index after the atom that starts at `at`: it ends at white space, a parenthesis or a quote.
fn atom_end(chars: &[char], at: usize) -> usize {
    chars[at..]
        .iter()
        .position(|c| c.is_ascii_whitespace() || matches!(c, '(' | ')' | '"'))
        .map_or(chars.len(), |len| at + len)
}

/// Whether `value` is exactly one item of kanata's syntax: an atom, a `"string"`, a raw string `r#"..."#`, or a
/// parenthesised list of items. A comment, a control character or an unclosed string or list is not.
fn is_one_item(value: &str) -> bool {
    if value.chars().any(char::is_control) {
        return false;
    }
    let chars: Vec<char> = value.chars().collect();
    let (mut at, mut depth, mut items) = (0, 0_usize, 0_usize);
    while at < chars.len() {
        let c = chars[at];
        if c.is_ascii_whitespace() {
            at += 1;
            continue;
        }
        if c == ')' {
            let Some(inner) = depth.checked_sub(1) else {
                return false;
            };
            depth = inner;
            at += 1;
            continue;
        }
        let next = chars.get(at + 1);
        if (c == ';' && next == Some(&';')) || (c == '#' && next == Some(&'|')) {
            return false;
        }
        if depth == 0 {
            items += 1;
        }
        let raw_string = c == 'r' && next == Some(&'#') && chars.get(at + 2) == Some(&'"');
        at = if c == '(' {
            depth += 1;
            at + 1
        } else if c == '"' || raw_string {
            let Some(end) = string_end(&chars, at) else {
                return false;
            };
            end
        } else {
            atom_end(&chars, at)
        };
    }
    depth == 0 && items == 1
}

// why: serde's skip_serializing_if passes a reference
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

fn default_rapid_event_delay() -> u16 {
    RAPID_EVENT_DELAY
}

// why: serde's skip_serializing_if passes a reference
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_default_rapid_event_delay(delay: &u16) -> bool {
    *delay == RAPID_EVENT_DELAY
}

/// The options of #48. Every field is left out of the file while it has kanata's own behaviour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefcfgOptions {
    /// `linux-continue-if-no-devs-found yes`: kanata keeps running when it finds no keyboard, instead of exiting.
    #[serde(default, skip_serializing_if = "is_false")]
    pub continue_if_no_devs_found: bool,
    /// `linux-device-detect-mode`; `None` leaves it to kanata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_detect_mode: Option<DetectMode>,
    /// `block-unmapped-keys yes`: every key `defsrc` does not hold does nothing. It needs `process-unmapped-keys yes`,
    /// which the config then has ([`crate::preset::Preset::processes_unmapped_keys`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub block_unmapped_keys: bool,
    /// `rapid-event-delay` in milliseconds; written only when it is not kanata's own [`RAPID_EVENT_DELAY`].
    #[serde(
        default = "default_rapid_event_delay",
        skip_serializing_if = "is_default_rapid_event_delay"
    )]
    pub rapid_event_delay: u16,
    /// `allow-hardware-repeat no`: the repeat events the keyboard or the system makes are dropped, not passed on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub drop_hardware_repeat: bool,
    /// `linux-x11-repeat-delay-rate`; `None` leaves the repeat to the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x11_repeat: Option<RepeatRate>,
    /// Any other option, written as given, in this order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raw: Vec<RawOption>,
}

impl Default for DefcfgOptions {
    fn default() -> Self {
        Self {
            continue_if_no_devs_found: false,
            device_detect_mode: None,
            block_unmapped_keys: false,
            rapid_event_delay: RAPID_EVENT_DELAY,
            drop_hardware_repeat: false,
            x11_repeat: None,
            raw: Vec::new(),
        }
    }
}

impl DefcfgOptions {
    /// Whether every option has kanata's own behaviour, so the file has none of them.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Checks the raw list: each entry ([`RawOption::check`]) and that no option is listed twice.
    ///
    /// # Errors
    /// The first [`RawError`].
    pub fn check(&self) -> Result<(), RawError> {
        for (at, option) in self.raw.iter().enumerate() {
            option.check()?;
            if self.raw[..at].iter().any(|o| o.name == option.name) {
                return Err(RawError::Twice(option.name.clone()));
            }
        }
        Ok(())
    }

    /// The `defcfg` lines of the options, without their indent: the named ones in the order of the page, then the raw
    /// ones in the order they were given.
    ///
    /// # Errors
    /// [`RawError`] when the raw list does not pass [`DefcfgOptions::check`] (a preset file can be edited by hand).
    pub fn lines(&self) -> Result<Vec<String>, RawError> {
        self.check()?;
        let mut out = Vec::new();
        if self.continue_if_no_devs_found {
            out.push("linux-continue-if-no-devs-found yes".to_owned());
        }
        if let Some(mode) = self.device_detect_mode {
            out.push(format!("linux-device-detect-mode {}", mode.kanata_name()));
        }
        if self.block_unmapped_keys {
            out.push("block-unmapped-keys yes".to_owned());
        }
        if self.rapid_event_delay != RAPID_EVENT_DELAY {
            out.push(format!("rapid-event-delay {}", self.rapid_event_delay));
        }
        if self.drop_hardware_repeat {
            out.push("allow-hardware-repeat no".to_owned());
        }
        if let Some(rate) = self.x11_repeat {
            out.push(format!(
                "linux-x11-repeat-delay-rate {},{}",
                rate.delay, rate.rate
            ));
        }
        out.extend(self.raw.iter().map(RawOption::line));
        Ok(out)
    }
}

/// The raw list as the page shows and edits it: a line each, the option and its value.
#[must_use]
pub fn raw_text(raw: &[RawOption]) -> String {
    raw.iter()
        .map(RawOption::line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reads the raw list from the page's text: a line each, the option's name and then its value, blank lines skipped. A
/// line with a name and no value is an option with an empty value, which [`RawOption::check`] refuses.
///
/// # Errors
/// [`RawError`] of the first entry that is refused, or an option listed twice.
pub fn parse_raw(text: &str) -> Result<Vec<RawOption>, RawError> {
    let options: Vec<RawOption> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (name, value) = line
                .split_once(char::is_whitespace)
                .map_or((line, ""), |(n, v)| (n, v.trim()));
            RawOption {
                name: name.to_owned(),
                value: value.to_owned(),
            }
        })
        .collect();
    let checked = DefcfgOptions {
        raw: options,
        ..DefcfgOptions::default()
    };
    checked.check()?;
    Ok(checked.raw)
}

#[cfg(test)]
mod tests;
