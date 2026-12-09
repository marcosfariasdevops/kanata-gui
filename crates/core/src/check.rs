//! Validating a config with `kanata --check` (ADR 0003).
//!
//! The gate for an apply is [`check_file`] on the candidate file in the directory kanata will read
//! it from, so `include` and environment variables resolve as they will at run time.
//! [`check_text`] feeds the text on stdin (`--cfg-stdin`): kanata then resolves no `include` and no
//! environment variables, so it is only a quick check of an app preset, never the gate.
//!
//! kanata exits 0 when the config parses and 1 when it does not. The diagnostics are kept as the
//! text kanata printed, unparsed. A pass proves the config parses, not that devices exist.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::kanata::spawn_retrying;

/// What `kanata --check` said.
#[derive(Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    /// Exit 0. `log` is kanata's output, which can hold warnings.
    Valid { log: String },
    /// Exit 1. `diagnostics` is kanata's output, with the error.
    Invalid { diagnostics: String },
}

fn outcome(out: &Output) -> io::Result<CheckOutcome> {
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    match out.status.code() {
        Some(0) => Ok(CheckOutcome::Valid { log: text }),
        Some(1) => Ok(CheckOutcome::Invalid { diagnostics: text }),
        other => Err(io::Error::other(format!(
            "kanata --check ended with {}: {text}",
            other.map_or_else(|| "a signal".to_owned(), |c| format!("exit {c}"))
        ))),
    }
}

/// Runs `kanata --check --cfg <cfg>`.
///
/// # Errors
/// kanata could not be run, or ended with neither exit 0 nor 1.
pub fn check_file(kanata: &Path, cfg: &Path) -> io::Result<CheckOutcome> {
    let child = spawn_retrying(
        Command::new(kanata)
            .args(["--check", "--cfg"])
            .arg(cfg)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    outcome(&child.wait_with_output()?)
}

/// Runs `kanata --check --cfg-stdin` with `text` on stdin. See the module note on its limits.
///
/// # Errors
/// kanata could not be run, or ended with neither exit 0 nor 1.
pub fn check_text(kanata: &Path, text: &str) -> io::Result<CheckOutcome> {
    let mut child = spawn_retrying(
        Command::new(kanata)
            .args(["--check", "--cfg-stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("kanata has no stdin"))?;
    let input = text.to_owned();
    // A thread, so a config larger than the pipe cannot block us while kanata fills its output.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output()?;
    // kanata may exit on a bad config before it reads all of stdin; that is its answer, not ours.
    let _ = writer.join();
    outcome(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for kanata: exits with `code` after printing its arguments and stdin.
    fn fake(dir: &Path, code: i32) -> std::path::PathBuf {
        let path = dir.join("kanata");
        std::fs::write(
            &path,
            format!("#!/bin/sh\necho \"args: $*\"\ncat\nexit {code}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("kanata-gui-check-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn exit_codes_map_to_outcomes() {
        let d = tmp("codes");
        let cfg = d.join("a.kbd");
        match check_file(&fake(&d, 0), &cfg).unwrap() {
            CheckOutcome::Valid { log } => assert!(log.contains("args: --check --cfg"), "{log}"),
            other @ CheckOutcome::Invalid { .. } => panic!("{other:?}"),
        }
        assert!(matches!(
            check_file(&fake(&d, 1), &cfg).unwrap(),
            CheckOutcome::Invalid { .. }
        ));
        assert!(check_file(&fake(&d, 2), &cfg).is_err());
        assert!(check_file(&d.join("missing"), &cfg).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn text_goes_to_stdin_even_when_large() {
        let d = tmp("stdin");
        let text = "x".repeat(1 << 20);
        match check_text(&fake(&d, 1), &text).unwrap() {
            CheckOutcome::Invalid { diagnostics } => {
                assert!(
                    diagnostics.contains("--check --cfg-stdin"),
                    "{}",
                    diagnostics.chars().take(80).collect::<String>()
                );
                assert!(diagnostics.contains(&text));
            }
            other @ CheckOutcome::Valid { .. } => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
