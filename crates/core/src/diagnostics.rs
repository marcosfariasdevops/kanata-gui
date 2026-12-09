//! The diagnostic report (#62): what a user pastes into a bug report. Assembled here from finished facts, so every
//! frontend copies the same text and a test reads it without a window.
//!
//! The report is in the English of the catalog and not in the user's language: it is read by whoever answers the bug
//! report, and a line says the same in every report. It holds no secret and no part of the user's presets: versions,
//! states, the settings' values, the active preset's name and the last journal lines of a failed unit. The home
//! directory is written as `~` wherever it occurs, journal lines included.

use std::path::Path;

use crate::about;
use crate::settings::Settings;
use crate::text::{self, Message};

/// What the report says, as the session knows it.
#[derive(Clone, Debug)]
pub struct Facts {
    pub flatpak: bool,
    /// What the search for the kanata program found, in words.
    pub kanata: Message,
    pub unit: Message,
    /// Why the unit failed or cannot be reached, when it did.
    pub failure: Option<Message>,
    pub link: Message,
    /// The active layer, or the words for there being none.
    pub layer: Message,
    /// What the keyboard access lacks; `None` when it is in order.
    pub access: Option<Message>,
    pub preset: Option<String>,
    pub settings: Settings,
    /// Where the key labels come from.
    pub layout_source: Message,
    /// The last journal lines of a failed unit, as systemd wrote them.
    pub journal: Vec<String>,
}

/// The report: one line per fact, the journal's lines last. `home` is the user's home directory, written as `~`.
#[must_use]
pub fn report(facts: &Facts, home: Option<&Path>) -> String {
    let say = |message: &Message| text::english(message);
    let sandbox = if facts.flatpak {
        Message::DiagFlatpak
    } else {
        Message::DiagNoSandbox
    };
    let setting = |value: Option<String>| value.unwrap_or_else(|| say(&Message::DiagDefault));
    let mut lines = vec![
        say(&Message::DiagTitle),
        say(&Message::DiagApp {
            version: about::VERSION.to_owned(),
        }),
        say(&sandbox),
        say(&Message::DiagKanata {
            state: say(&facts.kanata),
        }),
        say(&Message::DiagUnit {
            state: say(&facts.unit),
        }),
    ];
    if let Some(reason) = &facts.failure {
        lines.push(say(&Message::DiagFailure {
            reason: say(reason),
        }));
    }
    lines.push(say(&Message::DiagLink {
        state: say(&facts.link),
    }));
    lines.push(say(&Message::DiagLayer {
        layer: say(&facts.layer),
    }));
    lines.push(say(&Message::DiagAccess {
        state: facts
            .access
            .as_ref()
            .map_or_else(|| say(&Message::DiagAccessReady), say),
    }));
    lines.push(say(&Message::DiagPreset {
        name: facts
            .preset
            .clone()
            .unwrap_or_else(|| say(&Message::DiagNone)),
    }));
    lines.push(say(&Message::DiagSettings {
        port: setting(facts.settings.port.map(|p| p.to_string())),
        kanata: setting(
            facts
                .settings
                .kanata
                .as_ref()
                .map(|p| p.display().to_string()),
        ),
        layout: setting(facts.settings.layout.and_then(|layout| {
            serde_json::to_string(&layout)
                .ok()
                .map(|name| name.trim_matches('"').to_owned())
        })),
    }));
    lines.push(say(&Message::DiagLayoutSource {
        source: say(&facts.layout_source),
    }));
    if !facts.journal.is_empty() {
        lines.push(say(&Message::JournalTitle {
            count: u32::try_from(facts.journal.len()).unwrap_or(u32::MAX),
        }));
        lines.extend(facts.journal.iter().cloned());
    }
    let mut report = lines.join("\n");
    report.push('\n');
    redact(&report, home)
}

/// `text` with the home directory written as `~`. A home that is not an absolute path below the root is left alone, so
/// a missing one never rewrites every slash.
fn redact(text: &str, home: Option<&Path>) -> String {
    let Some(home) = home.and_then(Path::to_str).map(|h| h.trim_end_matches('/')) else {
        return text.to_owned();
    };
    if !home.starts_with('/') || home.len() < 2 {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(home) {
        // a longer name that merely starts with the home ("/home/ann" in "/home/anna") is another directory
        let whole = after
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')));
        out.push_str(before);
        out.push_str(if whole { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::layout::LayoutId;

    fn failed() -> Facts {
        Facts {
            flatpak: false,
            kanata: Message::DiagKanataFound {
                path: "/home/ann/.cargo/bin/kanata".to_owned(),
                version: "1.12.0".to_owned(),
            },
            unit: Message::UnitFailed,
            failure: Some(Message::FailExit),
            link: Message::LinkOff,
            layer: Message::NoLayer,
            access: None,
            preset: Some("main".to_owned()),
            settings: Settings::default(),
            layout_source: Message::DiagSourceKde,
            journal: vec![
                "kanata[1]: cannot open /home/ann/.config/kanata-gui/active.kbd".to_owned(),
                "kanata[1]: exit 1".to_owned(),
            ],
        }
    }

    #[test]
    fn a_failed_unit_is_reported_with_its_reason_and_its_journal() {
        let text = report(&failed(), Some(Path::new("/home/ann")));
        let expected = format!(
            "kanata-gui diagnostic information\n\
             App: kanata-gui {}\n\
             Runs in: no sandbox\n\
             kanata: ~/.cargo/bin/kanata, version 1.12.0\n\
             Unit: Failed\n\
             Why it failed: kanata exited with an error\n\
             Connection: Not connected\n\
             Layer: —\n\
             Keyboard access: ready\n\
             Active preset: main\n\
             Settings: port default, kanata default, keyboard layout default\n\
             Key labels from: KDE\n\
             Last 2 journal lines\n\
             kanata[1]: cannot open ~/.config/kanata-gui/active.kbd\n\
             kanata[1]: exit 1\n",
            about::VERSION
        );
        assert_eq!(text, expected);
    }

    #[test]
    fn a_report_without_a_failure_has_no_reason_and_no_journal() {
        let facts = Facts {
            unit: Message::UnitRunning,
            failure: None,
            journal: Vec::new(),
            flatpak: true,
            access: Some(Message::AccessNeeded),
            preset: None,
            settings: Settings {
                port: Some(6000),
                kanata: Some(PathBuf::from("/opt/kanata")),
                layout: Some(LayoutId::Ansi),
                custom_layout: None,
                follow_layer: false,
                keyboards: Vec::new(),
            },
            ..failed()
        };
        let text = report(&facts, None);
        assert!(text.contains("Runs in: a Flatpak\n"));
        assert!(!text.contains("Why it failed"));
        assert!(!text.contains("journal"));
        assert!(text.contains("Active preset: none\n"));
        assert!(text.contains("Settings: port 6000, kanata /opt/kanata, keyboard layout ansi\n"));
        assert!(text.contains("Keyboard access: "));
        assert!(!text.contains("Keyboard access: ready"));
    }

    #[test]
    fn the_home_directory_never_appears() {
        let text = report(&failed(), Some(Path::new("/home/ann/")));
        assert!(!text.contains("/home/ann"), "{text}");
    }

    #[test]
    fn only_the_home_directory_itself_is_rewritten() {
        let home = Some(Path::new("/home/ann"));
        assert_eq!(
            redact("/home/ann /home/anna /home/ann/x /home/ann", home),
            "~ /home/anna ~/x ~"
        );
        // no home, or one that would rewrite every slash
        assert_eq!(redact("/a /", None), "/a /");
        assert_eq!(redact("/a /", Some(Path::new("/"))), "/a /");
        assert_eq!(redact("/a", Some(Path::new("relative"))), "/a");
    }
}
