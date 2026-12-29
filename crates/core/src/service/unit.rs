//! The template unit `kanata-gui-kanata@.service`, the port drop-in of each instance, and the default TCP port.
//!
//! The unit settings are fixed by [ADR 0003](../../../../docs/adr/0003-drive-kanata.md) and [ADR 0007](../../../../docs/adr/0007-user-unit-and-foreign-kanata.md); the
//! template, the instances and their drop-ins by [ADR 0029](../../../../docs/adr/0029-a-preset-per-keyboard.md).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::instance::InstanceId;

/// The template the instances are made of.
pub const TEMPLATE_NAME: &str = "kanata-gui-kanata@.service";
/// What every unit of ours starts with: the template's instances (ADR 0029).
pub const UNIT_PREFIX: &str = "kanata-gui-kanata@";
/// The default instance's unit.
pub const UNIT_NAME: &str = "kanata-gui-kanata@default.service";
/// The one unit of the builds before ADR 0029, which the migration replaces.
pub const LEGACY_UNIT_NAME: &str = "kanata-gui-kanata.service";
/// The drop-in that holds an instance's port, in `<unit>.d/`.
pub const PORT_DROPIN: &str = "port.conf";
/// The variable the drop-in sets and `ExecStart` reads.
const PORT_VAR: &str = "KANATA_GUI_PORT";

/// The unit of `instance`: `kanata-gui-kanata@<instance>.service`.
#[must_use]
pub fn unit_name(instance: InstanceId) -> String {
    format!("{UNIT_PREFIX}{instance}.service")
}

/// Whether `name` is a unit of ours: an instance of the template, or the unit before the migration.
#[must_use]
pub fn is_ours(name: &str) -> bool {
    name.starts_with(UNIT_PREFIX) || name == LEGACY_UNIT_NAME
}

/// The directory of `instance`'s drop-ins, beside the template: `kanata-gui-kanata@<instance>.service.d`.
#[must_use]
pub fn dropin_dir_name(instance: InstanceId) -> String {
    format!("{}.d", unit_name(instance))
}

const PORT_BASE: u16 = 20_000;
const PORT_SPAN: u32 = 10_000;

/// The default TCP port for a user: 20000 plus the UID modulo 10000, so two users on one machine differ and the
/// port stays below the ephemeral range (ADR 0003).
#[must_use]
pub fn default_port(uid: u32) -> u16 {
    // uid % 10_000 is below 10_000, so it fits a u16 and PORT_BASE + it is at most 29_999: the sum cannot overflow
    let offset = (uid % PORT_SPAN) as u16;
    PORT_BASE + offset
}

/// Everything that goes into an instance's `ExecStart`: the template's part and the drop-in's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitSpec {
    /// Absolute path of the kanata binary (from `kanata::locate`).
    pub binary: PathBuf,
    /// Absolute path of the state directory, which holds every instance's `active@<instance>.kbd`.
    pub state_dir: PathBuf,
    /// The instance's TCP port, bound on 127.0.0.1, set by its drop-in. It exists only there: kanata has no config option
    /// for it.
    pub port: u16,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

/// `word` with what systemd.syntax gives a meaning escaped: `%` and `$` are doubled (specifiers and variables), a
/// backslash, a quote and a newline take a backslash.
fn escape(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// Whether a word must be double-quoted: it is empty or holds whitespace, a quote or a semicolon.
fn needs_quotes(word: &str) -> bool {
    word.is_empty()
        || word
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | ';'))
}

/// One word of an `ExecStart` line, quoted per systemd.syntax: [`escape`]d, and double-quoted when [`needs_quotes`].
fn exec_word(word: &str) -> String {
    let out = escape(word);
    if needs_quotes(word) {
        format!("\"{out}\"")
    } else {
        out
    }
}

/// The template's text. Its `ExecStart` runs `<state dir>/active@%i.kbd`, the instance's config, on the port its drop-in
/// sets.
///
/// # Errors
/// `InvalidInput` when a path is not absolute or not UTF-8.
pub fn template_text(spec: &UnitSpec) -> io::Result<String> {
    if !spec.binary.is_absolute() || !spec.state_dir.is_absolute() {
        return Err(invalid(
            "the kanata binary and the state directory must be absolute",
        ));
    }
    let binary = spec
        .binary
        .to_str()
        .ok_or_else(|| invalid("the kanata binary path is not UTF-8"))?;
    let state_dir = spec
        .state_dir
        .to_str()
        .ok_or_else(|| invalid("the state directory is not UTF-8"))?;
    // the directory is escaped and the file name keeps its specifier, `%i`, which systemd replaces with the instance
    let config = format!("{}/active@%i.kbd", escape(state_dir.trim_end_matches('/')));
    let config = if needs_quotes(state_dir) {
        format!("\"{config}\"")
    } else {
        config
    };
    let exec = [
        exec_word(binary),
        "--cfg".to_owned(),
        config,
        "--port".to_owned(),
        format!("127.0.0.1:${{{PORT_VAR}}}"),
        "--no-wait".to_owned(),
    ]
    .join(" ");
    Ok(format!(
        "# Written by kanata-gui; changes are overwritten.\n\
         [Unit]\n\
         Description=kanata keyboard remapper (kanata-gui, %i)\n\
         StartLimitIntervalSec=60\n\
         StartLimitBurst=5\n\
         \n\
         [Service]\n\
         Type=notify\n\
         ExecStart={exec}\n\
         Restart=on-failure\n\
         RestartSec=2\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    ))
}

/// The text of an instance's port drop-in.
#[must_use]
pub fn dropin_text(port: u16) -> String {
    format!(
        "# Written by kanata-gui; changes are overwritten.\n[Service]\nEnvironment={PORT_VAR}={port}\n"
    )
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `dir/name` atomically: a dot-prefixed `.tmp` file with a unique name (pid and counter) in the same
/// directory, fsynced, renamed over the target, then the directory is fsynced so the rename survives a crash. The
/// file mode is 0644: a unit file holds no secret and systemd reads it as the user. A failure removes the temp file
/// and leaves the old one.
///
/// # Errors
/// Any I/O error.
pub fn write_atomic(dir: &Path, name: &str, text: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, dir.join(name))?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> UnitSpec {
        UnitSpec {
            binary: "/usr/local/bin/kanata".into(),
            state_dir: "/home/u/.local/state/kanata-gui".into(),
            port: 21000,
        }
    }

    #[test]
    fn default_port_at_the_boundaries() {
        assert_eq!(default_port(0), 20_000);
        assert_eq!(default_port(1000), 21_000);
        assert_eq!(default_port(9999), 29_999);
        assert_eq!(default_port(10_000), 20_000);
        assert_eq!(default_port(u32::MAX), 27_295);
    }

    #[test]
    fn text_has_the_adr_settings_and_the_flags() {
        let text = template_text(&spec()).unwrap();
        assert!(text.contains(
            "ExecStart=/usr/local/bin/kanata --cfg /home/u/.local/state/kanata-gui/active@%i.kbd --port 127.0.0.1:${KANATA_GUI_PORT} --no-wait\n"
        ));
        assert_eq!(
            dropin_text(21000),
            "# Written by kanata-gui; changes are overwritten.\n[Service]\nEnvironment=KANATA_GUI_PORT=21000\n"
        );
        for line in [
            "Type=notify",
            "Restart=on-failure",
            "RestartSec=2",
            "StartLimitIntervalSec=60",
            "StartLimitBurst=5",
            "WantedBy=default.target",
        ] {
            assert!(text.lines().any(|l| l == line), "missing {line}");
        }
        assert!(!text.contains("sh -c"));
    }

    #[test]
    fn paths_are_quoted_per_systemd_syntax() {
        let spec = UnitSpec {
            binary: "/opt/my apps/kanata".into(),
            state_dir: "/home/u/100%/a\"b$c".into(),
            port: 1,
        };
        let text = template_text(&spec).unwrap();
        assert!(text.contains(
            "ExecStart=\"/opt/my apps/kanata\" --cfg \"/home/u/100%%/a\\\"b$$c/active@%i.kbd\" --port"
        ));
    }

    #[test]
    fn units_are_named_by_their_instance() {
        assert_eq!(unit_name(InstanceId::Default), UNIT_NAME);
        assert_eq!(
            unit_name(InstanceId::Keyboard(2)),
            "kanata-gui-kanata@2.service"
        );
        assert_eq!(
            dropin_dir_name(InstanceId::Keyboard(2)),
            "kanata-gui-kanata@2.service.d"
        );
        for ours in [UNIT_NAME, "kanata-gui-kanata@7.service", LEGACY_UNIT_NAME] {
            assert!(is_ours(ours), "{ours}");
        }
        assert!(!is_ours("kanata.service"));
    }

    #[test]
    fn the_unit_file_is_world_readable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("kanata-gui-unit-mode-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        write_atomic(&dir, "a.service", "x").unwrap();
        let mode = fs::metadata(dir.join("a.service"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// `systemd-analyze verify` on the generated text, when the tool is installed (the images have it).
    #[test]
    fn systemd_analyze_accepts_the_unit() {
        let dir =
            std::env::temp_dir().join(format!("kanata-gui-unit-verify-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // the verifier checks that ExecStart is an executable file: use the test binary
        let spec = UnitSpec {
            binary: std::env::current_exe().unwrap(),
            state_dir: "/tmp".into(),
            port: 21000,
        };
        write_atomic(&dir, TEMPLATE_NAME, &template_text(&spec).unwrap()).unwrap();
        let instance = InstanceId::Keyboard(1);
        write_atomic(
            &dir.join(dropin_dir_name(instance)),
            PORT_DROPIN,
            &dropin_text(21001),
        )
        .unwrap();
        // the verifier loads an instance from the template beside it, with its drop-in
        std::os::unix::fs::symlink(TEMPLATE_NAME, dir.join(unit_name(instance))).unwrap();
        // why: --user looks up the user manager's runtime directory, which a CI container has no session to set
        let out = std::process::Command::new("systemd-analyze")
            .env("XDG_RUNTIME_DIR", &dir)
            .arg("--user")
            .arg("verify")
            .arg(dir.join(unit_name(instance)))
            .output();
        match out {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!("skipped: systemd-analyze is not installed here");
            }
            Err(e) => panic!("systemd-analyze: {e}"),
            Ok(out) => assert!(
                out.status.success(),
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn relative_paths_are_refused() {
        let mut s = spec();
        s.binary = "kanata".into();
        assert_eq!(
            template_text(&s).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn write_atomic_replaces_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("kanata-gui-unit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        write_atomic(&dir, "a.service", "one").unwrap();
        write_atomic(&dir, "a.service", "two").unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.service")).unwrap(), "two");
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["a.service"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let dir = std::env::temp_dir().join(format!("kanata-gui-unit-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        write_atomic(&dir, "a.service", "old").unwrap();
        // a directory in the way of the rename makes it fail after the temp file exists
        fs::remove_file(dir.join("a.service")).unwrap();
        fs::create_dir(dir.join("a.service")).unwrap();
        assert!(write_atomic(&dir, "a.service", "new").is_err());
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["a.service"], "no temp file is left");
        fs::remove_dir_all(&dir).unwrap();
    }
}
