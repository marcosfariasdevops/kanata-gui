//! The real `systemctl` and `journalctl` behind [`Systemd`]: builds the arguments, runs the program, parses its text.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{Action, Scope, Systemd, SystemdError, UnitProperties};

/// The properties asked of `systemctl show`.
const PROPERTIES: [&str; 7] = [
    "LoadState",
    "ActiveState",
    "SubState",
    "Result",
    "MainPID",
    "UnitFileState",
    "ExecStart",
];

/// Runs the `systemctl` and `journalctl` programs found by name (or at the given paths).
#[derive(Debug, Clone)]
pub struct Systemctl {
    systemctl: PathBuf,
    journalctl: PathBuf,
}

impl Default for Systemctl {
    fn default() -> Self {
        Self {
            systemctl: "systemctl".into(),
            journalctl: "journalctl".into(),
        }
    }
}

impl Systemctl {
    /// Uses the given programs instead of the ones on PATH.
    #[must_use]
    pub fn with_programs(systemctl: PathBuf, journalctl: PathBuf) -> Self {
        Self {
            systemctl,
            journalctl,
        }
    }
}

fn scoped(scope: Scope, rest: &[&str]) -> Vec<String> {
    let mut args = Vec::new();
    if scope == Scope::User {
        args.push("--user".to_owned());
    }
    args.extend(rest.iter().map(|s| (*s).to_owned()));
    args
}

/// Arguments of `systemctl` for one action.
#[must_use]
pub fn action_args(scope: Scope, action: Action, unit: &str) -> Vec<String> {
    let verb = match action {
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Restart => "restart",
        Action::Enable => "enable",
        Action::Disable => "disable",
        Action::ResetFailed => "reset-failed",
    };
    scoped(scope, &[verb, unit])
}

/// Arguments of `systemctl show` for one unit.
#[must_use]
pub fn show_args(scope: Scope, unit: &str) -> Vec<String> {
    let mut rest = vec!["show", "--no-pager"];
    let props: Vec<String> = PROPERTIES
        .iter()
        .map(|p| format!("--property={p}"))
        .collect();
    rest.extend(props.iter().map(String::as_str));
    rest.push(unit);
    scoped(scope, &rest)
}

/// Arguments of `systemctl list-units` for service units.
#[must_use]
pub fn list_args(scope: Scope) -> Vec<String> {
    scoped(
        scope,
        &[
            "list-units",
            "--type=service",
            "--all",
            "--plain",
            "--no-legend",
            "--no-pager",
        ],
    )
}

/// Arguments of `journalctl` for the last `lines` of a user unit.
#[must_use]
pub fn journal_args(unit: &str, lines: usize) -> Vec<String> {
    let n = lines.to_string();
    scoped(
        Scope::User,
        &[
            "--unit",
            unit,
            "--lines",
            &n,
            "--no-pager",
            "--output=short-iso",
        ],
    )
}

/// The unit names in `systemctl list-units --plain --no-legend` output: the first column of each line.
#[must_use]
pub fn parse_unit_list(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            l.split_whitespace()
                .find(|w| !matches!(*w, "●" | "*" | "×"))
        })
        .filter(|w| w.contains('.'))
        .map(str::to_owned)
        .collect()
}

fn run(program: &PathBuf, args: &[String]) -> Result<String, SystemdError> {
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

impl Systemd for Systemctl {
    fn daemon_reload(&self, scope: Scope) -> Result<(), SystemdError> {
        run(&self.systemctl, &scoped(scope, &["daemon-reload"])).map(drop)
    }

    fn action(&self, scope: Scope, action: Action, unit: &str) -> Result<(), SystemdError> {
        run(&self.systemctl, &action_args(scope, action, unit)).map(drop)
    }

    fn properties(&self, scope: Scope, unit: &str) -> Result<UnitProperties, SystemdError> {
        run(&self.systemctl, &show_args(scope, unit)).map(|t| UnitProperties::parse(&t))
    }

    fn list_services(&self, scope: Scope) -> Result<Vec<String>, SystemdError> {
        run(&self.systemctl, &list_args(scope)).map(|t| parse_unit_list(&t))
    }

    fn journal(&self, unit: &str, lines: usize) -> Result<Vec<String>, SystemdError> {
        run(&self.journalctl, &journal_args(unit, lines))
            .map(|t| t.lines().map(str::to_owned).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_carry_the_scope() {
        assert_eq!(
            action_args(Scope::User, Action::Start, "a.service"),
            ["--user", "start", "a.service"]
        );
        assert_eq!(
            action_args(Scope::System, Action::ResetFailed, "a.service"),
            ["reset-failed", "a.service"]
        );
        assert_eq!(
            journal_args("a.service", 5)[..3],
            ["--user", "--unit", "a.service"]
        );
        let show = show_args(Scope::User, "a.service");
        assert_eq!(show[..2], ["--user", "show"]);
        assert!(show.contains(&"--property=ExecStart".to_owned()));
        assert_eq!(show.last().unwrap(), "a.service");
    }

    #[test]
    fn unit_list_takes_the_first_column() {
        let text = "kanata.service loaded active running Kanata\n\
                    ● broken.service loaded failed failed Broken\n\
                    \n\
                    dbus.service loaded active running D-Bus\n";
        assert_eq!(
            parse_unit_list(text),
            ["kanata.service", "broken.service", "dbus.service"]
        );
    }
}
