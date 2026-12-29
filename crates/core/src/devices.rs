//! The keyboards of the machine, and how a config names one to leave alone (#31).
//!
//! The list is read from the kernel's `/proc/bus/input/devices` behind [`DeviceSource`], never from the text
//! `kanata --list` prints (#6). A device's name comes from the system and is untrusted: it is written into the config as
//! a quoted string of kanata's own syntax ([`config_atom`]), and a name that no string of that syntax can hold is never
//! written ([`writable`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;

use crate::settings::Claim;

/// The name of the virtual device kanata makes its output on (`linux-output-device-name`'s default, which the generator
/// never changes). Listing it would let the user exclude kanata's own output.
pub const KANATA_OUTPUT_NAME: &str = "kanata";

/// The key bit of the event types a device reports (`EV_KEY`, bit 1).
const EV_KEY: u64 = 1 << 1;

/// The most of the kernel's list that is read: it is a few KiB, and a source that is not the kernel's stays bounded.
const MAX_LIST: u64 = 1 << 20;

/// The longest name written, in bytes: the kernel's names are far shorter, and a preset file stays small.
const MAX_NAME: usize = 255;

/// What kind of input node a device is, as kanata would grab it under a claimed name (ADR 0029).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeKind {
    /// It has keys and the `kbd` handler.
    Keyboard,
    /// It has a `mouse` handler.
    Mouse,
    /// Anything else with the name: a consumer-control node, a power button.
    Other,
}

/// One input node: its name and kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub kind: NodeKind,
}

/// Where the keyboards come from; tests and the session's fake replace it.
pub trait DeviceSource {
    /// The names of the machine's keyboards, without kanata's own output device.
    ///
    /// # Errors
    /// The source could not be read.
    fn keyboards(&self) -> io::Result<Vec<String>>;

    /// Every input node, without kanata's own output device: what a claim of a name takes (ADR 0029). A source that knows
    /// only the keyboards reports each as one keyboard node.
    ///
    /// # Errors
    /// The source could not be read.
    fn nodes(&self) -> io::Result<Vec<Node>> {
        Ok(self
            .keyboards()?
            .into_iter()
            .map(|name| Node {
                name,
                kind: NodeKind::Keyboard,
            })
            .collect())
    }
}

/// The kernel's list of input devices, `/proc/bus/input/devices`.
#[derive(Clone, Debug)]
pub struct ProcDevices {
    path: PathBuf,
}

impl ProcDevices {
    /// The kernel's own file.
    #[must_use]
    pub fn system() -> Self {
        Self::at(PathBuf::from("/proc/bus/input/devices"))
    }

    /// A file in the kernel's format, for a test.
    #[must_use]
    pub const fn at(path: PathBuf) -> Self {
        Self { path }
    }
}

impl ProcDevices {
    fn text(&self) -> io::Result<String> {
        let mut bytes = Vec::new();
        fs::File::open(&self.path)?
            .take(MAX_LIST)
            .read_to_end(&mut bytes)?;
        // a name that is not UTF-8 reads with U+FFFD in it, which [`writable`] refuses
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl DeviceSource for ProcDevices {
    fn keyboards(&self) -> io::Result<Vec<String>> {
        Ok(parse_proc(&self.text()?))
    }

    fn nodes(&self) -> io::Result<Vec<Node>> {
        Ok(parse_nodes(&self.text()?))
    }
}

/// The keyboards of a `/proc/bus/input/devices` text, sorted, each name once: the devices with the `kbd` handler, which
/// the kernel gives to a device with keys, except kanata's own output device.
///
/// A block is a device when it has exactly one `I:`, one `N: Name=`, one `H: Handlers=` and one `B: EV=` line, and the
/// event types of the last have the key bit (a device with no keys is no keyboard). The kernel prints a name as it is,
/// so a name with a newline in it could pass for more lines or another block: such a block is skipped, as is one whose
/// name is not between quotes. A forged line inside a hostile name cannot be told from a real one in this format, so
/// the name is also refused when it is written ([`writable`] turns down a control character such as that newline).
/// Whether kanata grabs a device with the `kbd` handler (a power button has it too) is kanata's to decide.
#[must_use]
pub fn parse_proc(text: &str) -> Vec<String> {
    let found: BTreeSet<String> = parse_nodes(text)
        .into_iter()
        .filter(|node| node.kind == NodeKind::Keyboard)
        .map(|node| node.name)
        .collect();
    found.into_iter().collect()
}

/// Every input node of a `/proc/bus/input/devices` text, in its order, except kanata's own output device; a block is
/// read as [`parse_proc`] says. A keyboard is a node with keys and the `kbd` handler, a mouse one with a `mouse`
/// handler, and any other is other.
#[must_use]
pub fn parse_nodes(text: &str) -> Vec<Node> {
    let mut found = Vec::new();
    for block in text.split("\n\n") {
        let (mut ids, mut named, mut handled, mut events) = (0, Vec::new(), Vec::new(), Vec::new());
        for line in block.lines() {
            if line.starts_with("I: ") {
                ids += 1;
            } else if let Some(name) = line.strip_prefix("N: Name=") {
                named.push(name);
            } else if let Some(handlers) = line.strip_prefix("H: Handlers=") {
                handled.push(handlers);
            } else if let Some(bits) = line.strip_prefix("B: EV=") {
                events.push(u64::from_str_radix(bits.trim(), 16).ok());
            }
        }
        let ([name], [handlers], [Some(events)], 1) =
            (named.as_slice(), handled.as_slice(), events.as_slice(), ids)
        else {
            continue;
        };
        let Some(name) = name
            .strip_prefix('"')
            .and_then(|name| name.strip_suffix('"'))
        else {
            continue;
        };
        if name == KANATA_OUTPUT_NAME {
            continue;
        }
        let kind = if events & EV_KEY != 0 && handlers.split_whitespace().any(|h| h == "kbd") {
            NodeKind::Keyboard
        } else if handlers.split_whitespace().any(|h| h.starts_with("mouse")) {
            NodeKind::Mouse
        } else {
            NodeKind::Other
        };
        found.push(Node {
            name: name.to_owned(),
            kind,
        });
    }
    found
}

/// Whether kanata's config can name a device `name` exactly: it is not empty or longer than a name can be, holds no
/// control character and no U+FFFD, and does not hold `"#`, which ends the one string form that can hold a quote.
#[must_use]
pub fn writable(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.chars().any(|c| c.is_control() || c == '\u{FFFD}')
        && !name.contains("\"#")
}

/// The device `name` as an atom of kanata's config, `None` when it is not [`writable`].
///
/// kanata's strings have no escapes: `"..."` ends at the next quote (parser/src/cfg/sexpr.rs), so a name with a quote is
/// written as the raw string `r#"..."#`, which ends at the first `"#`. Each name is a list item of its own, so a colon
/// in it is no separator (`parse_dev` splits only a lone atom).
#[must_use]
pub fn config_atom(name: &str) -> Option<String> {
    if !writable(name) {
        return None;
    }
    Some(if name.contains('"') {
        format!("r#\"{name}\"#")
    } else {
        format!("\"{name}\"")
    })
}

/// One line of the list of keyboards the settings page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// kanata leaves the keyboard alone.
    pub excluded: bool,
    /// The machine has the keyboard now; an excluded one that is unplugged stays in the list, so it can be taken out.
    pub connected: bool,
    /// The keyboard can be excluded: its name can be written. One already excluded can always be taken out.
    pub excludable: bool,
}

/// The rows for the keyboards `connected` now and the names `excluded`, by name.
#[must_use]
pub fn rows(connected: &[String], excluded: &BTreeSet<String>) -> Vec<Row> {
    let mut all: BTreeMap<&str, bool> = BTreeMap::new();
    for name in excluded {
        all.insert(name, false);
    }
    for name in connected {
        all.insert(name, true);
    }
    all.into_iter()
        .map(|(name, connected)| {
            let excluded = excluded.contains(name);
            Row {
                name: name.to_owned(),
                excluded,
                connected,
                excludable: excluded || writable(name),
            }
        })
        .collect()
}

/// One line of the keyboards section of the settings (ADR 0029): a connected keyboard or a claimed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimRow {
    pub name: String,
    /// The machine has a node of this name now.
    pub connected: bool,
    /// How many input nodes have the name: a claim takes every one of them.
    pub devices: u32,
    /// The kinds of those nodes, each once, in order.
    pub kinds: Vec<NodeKind>,
    /// The instance of its claim, if it has one.
    pub claim: Option<Claim>,
    /// It can be claimed: its name can be written. A claimed one can always be released.
    pub claimable: bool,
}

/// The rows for the keyboards among `nodes` and the names `claims` hold, by name.
#[must_use]
pub fn claim_rows(nodes: &[Node], claims: &[Claim]) -> Vec<ClaimRow> {
    let mut names: BTreeSet<&str> = nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Keyboard)
        .map(|n| n.name.as_str())
        .collect();
    names.extend(claims.iter().map(|c| c.name.as_str()));
    names
        .into_iter()
        .map(|name| {
            let of_name: Vec<&Node> = nodes.iter().filter(|n| n.name == name).collect();
            let kinds: BTreeSet<NodeKind> = of_name.iter().map(|n| n.kind).collect();
            let claim = claims.iter().find(|c| c.name == name).cloned();
            ClaimRow {
                name: name.to_owned(),
                connected: !of_name.is_empty(),
                devices: u32::try_from(of_name.len()).unwrap_or(u32::MAX),
                kinds: kinds.into_iter().collect(),
                claimable: claim.is_some() || writable(name),
                claim,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
