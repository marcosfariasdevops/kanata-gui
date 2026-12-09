//! The first-run checks (#15): what kanata needs before it can remap the keyboard, each as a typed value a frontend draws.
//!
//! The values come from what other modules found (the kanata binary, [`locate`](crate::kanata::locate); other kanata,
//! [`conflict`](crate::conflict); the desktop's XKB layout, [`xkb`](crate::xkb)); this module decides whether each one
//! passes and what the page offers. The session adds the keyboard access, and words the kanata found as a start does. The session sequences them and adds the keyboard access.

use std::path::{Path, PathBuf};

use crate::conflict::{Detection, Remedy};
use crate::kanata::locate::Located;
use crate::layout::LayoutId;
use crate::text::Message;
use crate::xkb::Names;

/// The kanata binary the app would run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KanataCheck {
    /// A kanata new enough and with its TCP server. One found in place of a broken bundled kanata passes too: the
    /// session's notice of the installation says so.
    Ready { version: String },
    /// No usable kanata: what the search found. `chosen` when it is the binary the settings name, which the bundled one
    /// can replace; otherwise what the package brings cannot be used (`Located::BrokenInstall`), or nothing was found.
    Unusable { located: Located, chosen: bool },
}

impl KanataCheck {
    /// The check for what [`locate`](crate::kanata::locate::locate) found; `chosen` when the settings name a binary.
    #[must_use]
    pub fn new(located: Located, chosen: bool) -> Self {
        match located {
            Located::Found {
                version,
                tcp_server: true,
                ..
            } => Self::Ready {
                version: version.to_string(),
            },
            located => Self::Unusable { located, chosen },
        }
    }

    #[must_use]
    pub const fn passed(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    /// Whether the page offers to use the bundled kanata in place of the one the user chose.
    #[must_use]
    pub const fn offers_bundled(&self) -> bool {
        matches!(self, Self::Unusable { chosen: true, .. })
    }
}

/// Another kanata that would fight the app's for the keyboard, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherKanata {
    /// What it is and what to do about it.
    pub message: Message,
    /// The command the user runs in a terminal, when the app cannot act itself.
    pub command: Option<String>,
    /// The user unit the app can stop and disable from the page.
    pub stop_unit: Option<String>,
}

impl OtherKanata {
    /// Whether it holds the checks back: it surely is a kanata, which the app or the user can stop. One that only may be
    /// (a unit named for kanata whose command could not be read) is shown and does not.
    #[must_use]
    pub const fn blocks(&self) -> bool {
        self.command.is_some() || self.stop_unit.is_some()
    }
}

/// The other kanata found, and whether a place could not be searched, behind which one may hide.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Others {
    pub found: Vec<OtherKanata>,
    pub partial: bool,
}

impl Others {
    /// Whether the check passes: nothing found holds the checks back.
    #[must_use]
    pub fn passed(&self) -> bool {
        !self.found.iter().any(OtherKanata::blocks)
    }
}

/// Every other kanata [`conflict::detect`](crate::conflict::detect) found, and whether it skipped a place.
#[must_use]
pub fn others(detection: &Detection) -> Others {
    let found = detection
        .findings
        .iter()
        .map(|finding| match &finding.remedy {
            Remedy::StopAndDisable { unit } => OtherKanata {
                message: Message::ConflictUserUnit { unit: unit.clone() },
                command: None,
                stop_unit: Some(unit.clone()),
            },
            Remedy::Command {
                explanation,
                command,
            } => OtherKanata {
                message: explanation.clone(),
                command: Some(command.clone()),
                stop_unit: None,
            },
            Remedy::Explain { explanation } => OtherKanata {
                message: explanation.clone(),
                command: None,
                stop_unit: None,
            },
        })
        .collect();
    Others {
        found,
        partial: !detection.skipped.is_empty(),
    }
}

/// The physical layout of the keyboard: the one the user picked, and the guess that stands in until they do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutCheck {
    pub chosen: Option<LayoutId>,
    pub guess: LayoutId,
}

impl LayoutCheck {
    #[must_use]
    pub const fn passed(&self) -> bool {
        self.chosen.is_some()
    }

    /// The layout in use: the chosen one, or the guess.
    #[must_use]
    pub fn current(&self) -> LayoutId {
        self.chosen.unwrap_or(self.guess)
    }
}

/// The XKB layouts typed on ISO keyboards, by their XKB name: most of Europe's. Every other layout is guessed ANSI,
/// and `br` (or the `abnt2` model) ABNT2. A guess only: the page asks the user to confirm or pick another.
const ISO_LAYOUTS: [&str; 26] = [
    "gb", "ie", "de", "at", "ch", "fr", "be", "es", "pt", "it", "se", "no", "dk", "fi", "is", "ee",
    "lv", "lt", "cz", "sk", "hu", "si", "hr", "ro", "gr", "tr",
];

/// The full-size physical layout a keyboard with the XKB layout `names` most likely has.
#[must_use]
pub fn guess_layout(names: &Names) -> LayoutId {
    if names.layout == "br" || names.model == "abnt2" {
        LayoutId::Abnt2
    } else if ISO_LAYOUTS.contains(&names.layout.as_str()) {
        LayoutId::Iso
    } else {
        LayoutId::Ansi
    }
}

/// The names kanata's own config goes by in its directory (`$XDG_CONFIG_HOME/kanata`): kanata's default path, then the
/// one in upstream's systemd example.
const KANATA_CONFIGS: [&str; 2] = ["kanata.kbd", "config.kbd"];

/// A config of kanata's own in `dir`, kanata's config directory, if there is one: the page notices it.
#[must_use]
pub fn kanata_config(dir: &Path) -> Option<PathBuf> {
    KANATA_CONFIGS
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conflict::{Finding, Kind};
    use crate::kanata::locate::{BundledProblem, Version};
    use crate::service::Scope;

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn a_kanata_with_its_tcp_server_passes_even_in_place_of_a_broken_bundled_one() {
        for bundled_problem in [
            None,
            Some(BundledProblem::Missing {
                path: "/usr/libexec/kanata-gui/kanata".into(),
            }),
        ] {
            let check = KanataCheck::new(
                Located::Found {
                    path: "/usr/bin/kanata".into(),
                    version: version("1.12.0"),
                    tcp_server: true,
                    bundled_problem,
                },
                false,
            );
            assert_eq!(
                check,
                KanataCheck::Ready {
                    version: "1.12.0".into()
                }
            );
            assert!(check.passed());
            assert!(!check.offers_bundled());
        }
    }

    #[test]
    fn a_broken_installation_fails_and_offers_nothing_to_replace_it() {
        let check = KanataCheck::new(
            Located::BrokenInstall(BundledProblem::Missing {
                path: "/usr/libexec/kanata-gui/kanata".into(),
            }),
            false,
        );
        assert!(!check.passed());
        assert!(!check.offers_bundled());
    }

    #[test]
    fn a_chosen_kanata_too_old_without_its_tcp_server_or_broken_offers_the_bundled_one() {
        for located in [
            Located::TooOld {
                path: "/opt/kanata".into(),
                version: version("1.6.0"),
                minimum: version("1.12.0"),
            },
            Located::Found {
                path: "/opt/kanata".into(),
                version: version("1.12.0"),
                tcp_server: false,
                bundled_problem: None,
            },
            Located::Broken {
                path: "/opt/kanata".into(),
                reason: "exec format error".into(),
            },
        ] {
            let check = KanataCheck::new(located, true);
            assert!(!check.passed());
            assert!(check.offers_bundled());
        }
    }

    #[test]
    fn a_user_unit_can_be_stopped_and_a_system_unit_gets_its_command() {
        let detection = Detection {
            findings: vec![
                Finding {
                    kind: Kind::UserUnit {
                        unit: "kanata.service".into(),
                        active: true,
                        enabled: true,
                    },
                    remedy: Remedy::StopAndDisable {
                        unit: "kanata.service".into(),
                    },
                },
                Finding {
                    kind: Kind::SystemUnit {
                        unit: "kanata.service".into(),
                        active: true,
                        enabled: false,
                    },
                    remedy: Remedy::Command {
                        explanation: Message::ConflictSystemUnit {
                            unit: "kanata.service".into(),
                        },
                        command: "sudo systemctl stop kanata.service".into(),
                    },
                },
                Finding {
                    kind: Kind::PossibleUnit {
                        scope: Scope::User,
                        unit: "kanata-x.service".into(),
                    },
                    remedy: Remedy::Explain {
                        explanation: Message::ConflictProcessOwn { pid: 1 },
                    },
                },
            ],
            skipped: Vec::new(),
        };
        let all = others(&detection);
        assert!(!all.partial);
        assert!(!all.passed());
        let found = &all.found;
        assert_eq!(found[0].stop_unit.as_deref(), Some("kanata.service"));
        assert_eq!(found[0].command, None);
        assert_eq!(found[1].stop_unit, None);
        assert_eq!(
            found[1].command.as_deref(),
            Some("sudo systemctl stop kanata.service")
        );
        assert_eq!((&found[2].command, &found[2].stop_unit), (&None, &None));
        assert!(!found[2].blocks());
        let possible = Others {
            found: vec![found[2].clone()],
            partial: false,
        };
        assert!(possible.passed());
        let none = others(&Detection {
            findings: Vec::new(),
            skipped: vec!["processes".into()],
        });
        assert_eq!(
            none,
            Others {
                found: Vec::new(),
                partial: true
            }
        );
        assert!(none.passed());
    }

    #[test]
    fn the_layout_is_guessed_from_xkb_and_passes_once_chosen() {
        assert_eq!(guess_layout(&Names::new("br", "")), LayoutId::Abnt2);
        assert_eq!(guess_layout(&Names::new("de", "nodeadkeys")), LayoutId::Iso);
        assert_eq!(guess_layout(&Names::new("us", "")), LayoutId::Ansi);
        assert_eq!(guess_layout(&Names::new("jp", "")), LayoutId::Ansi);
        let names = Names {
            model: "abnt2".into(),
            ..Names::new("us", "intl")
        };
        assert_eq!(guess_layout(&names), LayoutId::Abnt2);
        let guessed = LayoutCheck {
            chosen: None,
            guess: LayoutId::Iso,
        };
        assert!(!guessed.passed());
        assert_eq!(guessed.current(), LayoutId::Iso);
        let chosen = LayoutCheck {
            chosen: Some(LayoutId::Ansi60),
            ..guessed
        };
        assert!(chosen.passed());
        assert_eq!(chosen.current(), LayoutId::Ansi60);
    }

    #[test]
    fn kanatas_own_config_is_noticed_by_either_name() {
        let dir = std::env::temp_dir().join(format!("kanata-gui-first-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(kanata_config(&dir), None);
        std::fs::write(dir.join("config.kbd"), "").unwrap();
        assert_eq!(kanata_config(&dir), Some(dir.join("config.kbd")));
        std::fs::write(dir.join("kanata.kbd"), "").unwrap();
        assert_eq!(kanata_config(&dir), Some(dir.join("kanata.kbd")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
