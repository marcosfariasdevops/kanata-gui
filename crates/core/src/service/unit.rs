//! The text and the file of the unit `kanata-gui-kanata.service`, and the default TCP port.
//!
//! The unit settings are fixed by [ADR 0003](../../../../docs/adr/0003-drive-kanata.md) and [ADR 0007](../../../../docs/adr/0007-user-unit-and-foreign-kanata.md).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The name of the unit the app owns.
pub const UNIT_NAME: &str = "kanata-gui-kanata.service";

const PORT_BASE: u16 = 20_000;
const PORT_SPAN: u32 = 10_000;

/// The default TCP port for a user: 20000 plus the UID modulo 10000, so two users on one machine differ and the
/// port stays below the ephemeral range (ADR 0003).
#[must_use]
pub fn default_port(uid: u32) -> u16 {
    // why: uid % 10_000 is below 10_000, so it fits a u16 and PORT_BASE + it is at most 29_999: no cast can truncate
    // and the sum cannot overflow
    #[allow(clippy::cast_possible_truncation)]
    let offset = (uid % PORT_SPAN) as u16;
    PORT_BASE + offset
}

/// Everything that goes into the unit's `ExecStart`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitSpec {
    /// Absolute path of the kanata binary (from `kanata::locate`).
    pub binary: PathBuf,
    /// Absolute path of the generated active.kbd.
    pub config: PathBuf,
    /// The TCP port, bound on 127.0.0.1. It exists only here: kanata has no config option for it.
    pub port: u16,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

/// One word of an `ExecStart` line, quoted per systemd.syntax: `%` and `$` are doubled (specifiers and variables),
/// a word with whitespace, quotes or a semicolon is double-quoted.
fn exec_word(word: &str) -> String {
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
    let quote = word.is_empty()
        || word
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | ';'));
    if quote { format!("\"{out}\"") } else { out }
}

/// The unit file's text.
///
/// # Errors
/// `InvalidInput` when a path is not absolute or not UTF-8.
pub fn unit_text(spec: &UnitSpec) -> io::Result<String> {
    if !spec.binary.is_absolute() || !spec.config.is_absolute() {
        return Err(invalid(
            "the kanata binary and the config path must be absolute",
        ));
    }
    let binary = spec
        .binary
        .to_str()
        .ok_or_else(|| invalid("the kanata binary path is not UTF-8"))?;
    let config = spec
        .config
        .to_str()
        .ok_or_else(|| invalid("the config path is not UTF-8"))?;
    let exec = [
        exec_word(binary),
        "--cfg".to_owned(),
        exec_word(config),
        "--port".to_owned(),
        format!("127.0.0.1:{}", spec.port),
        "--no-wait".to_owned(),
    ]
    .join(" ");
    Ok(format!(
        "# Written by kanata-gui; changes are overwritten.\n\
         [Unit]\n\
         Description=kanata keyboard remapper (kanata-gui)\n\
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
            config: "/home/u/.local/state/kanata-gui/active.kbd".into(),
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
        let text = unit_text(&spec()).unwrap();
        assert!(text.contains(
            "ExecStart=/usr/local/bin/kanata --cfg /home/u/.local/state/kanata-gui/active.kbd --port 127.0.0.1:21000 --no-wait\n"
        ));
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
            config: "/home/u/100%/a\"b$c.kbd".into(),
            port: 1,
        };
        let text = unit_text(&spec).unwrap();
        assert!(text.contains(
            "ExecStart=\"/opt/my apps/kanata\" --cfg \"/home/u/100%%/a\\\"b$$c.kbd\" --port"
        ));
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
            config: "/tmp/active.kbd".into(),
            port: 21000,
        };
        write_atomic(
            &dir,
            "kanata-gui-kanata.service",
            &unit_text(&spec).unwrap(),
        )
        .unwrap();
        // why: --user looks up the user manager's runtime directory, which a CI container has no session to set
        let out = std::process::Command::new("systemd-analyze")
            .env("XDG_RUNTIME_DIR", &dir)
            .arg("--user")
            .arg("verify")
            .arg(dir.join("kanata-gui-kanata.service"))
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
            unit_text(&s).unwrap_err().kind(),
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
