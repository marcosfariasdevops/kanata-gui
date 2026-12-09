//! The `journalctl --user` call: systemd has no D-Bus interface for the journal (ADR 0013).

use std::path::Path;
use std::process::{Command, Stdio};

use super::SystemdError;

/// Arguments of `journalctl` for the last `lines` of a user unit.
#[must_use]
pub fn journal_args(unit: &str, lines: usize) -> Vec<String> {
    let n = lines.to_string();
    [
        "--user",
        "--unit",
        unit,
        "--lines",
        &n,
        "--no-pager",
        "--output=short-iso",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Runs `program` and returns its output.
pub(super) fn run(program: &Path, args: &[String]) -> Result<String, SystemdError> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| SystemdError(format!("{}: {e}", program.display())))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let mut message = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        if message.is_empty() {
            message = format!("{} failed: {}", program.display(), out.status);
        }
        Err(SystemdError(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_journal_is_asked_for_a_user_unit() {
        assert_eq!(
            journal_args("a.service", 5)[..3],
            ["--user", "--unit", "a.service"]
        );
        assert_eq!(journal_args("a.service", 5)[4], "5");
    }
}
