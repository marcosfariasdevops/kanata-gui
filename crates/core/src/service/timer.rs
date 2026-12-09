//! The transient timer and its service that revert an unconfirmed apply ([ADR 0012](../../../../docs/adr/0012-revert-outlives-the-app.md)):
//! what one `StartTransientUnit` call makes, as values. The D-Bus implementation turns them into systemd's properties.

use std::io;
use std::path::Path;
use std::time::Duration;

/// The revert timer's name.
pub const REVERT_TIMER: &str = "kanata-gui-revert.timer";
/// The service the revert timer starts, made with it as its auxiliary unit.
pub const REVERT_SERVICE: &str = "kanata-gui-revert.service";

/// systemd's default `AccuracyUSec` of one minute would let the timer fire up to a minute late (ADR 0012).
pub const ACCURACY: Duration = Duration::from_secs(1);

/// A monotonic timer and the oneshot service it starts once, made together. The timer has `RemainAfterElapse=false`,
/// so it is unloaded once it fired and the name is free for the next one; the service has
/// `CollectMode=inactive-or-failed`, so a failed run does not keep its name taken either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransientTimer {
    /// The timer unit's name.
    pub timer: String,
    /// The service unit's name.
    pub service: String,
    /// `OnActiveSec`: how long after it is made the timer fires.
    pub after: Duration,
    /// `AccuracyUSec`.
    pub accuracy: Duration,
    /// The service's `ExecStart`: the program's absolute path, then its arguments.
    pub command: Vec<String>,
}

fn utf8<'a>(path: &'a Path, what: &str) -> io::Result<&'a str> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{what} {} is not absolute", path.display()),
        ));
    }
    path.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{what} {} is not UTF-8", path.display()),
        )
    })
}

impl TransientTimer {
    /// The revert timer: after `after`, `<ctl> revert --state-dir <state_dir>`. Both paths come from the caller, resolved
    /// at each apply, so the service never runs an older path than the countdown's (ADR 0012, "A kanata-gui-ctl that
    /// moved").
    ///
    /// # Errors
    /// `InvalidInput` when a path is not absolute or not UTF-8.
    pub fn revert(ctl: &Path, state_dir: &Path, after: Duration) -> io::Result<Self> {
        let ctl = utf8(ctl, "the program")?;
        let state_dir = utf8(state_dir, "the state directory")?;
        Ok(Self {
            timer: REVERT_TIMER.to_owned(),
            service: REVERT_SERVICE.to_owned(),
            after,
            accuracy: ACCURACY,
            command: [ctl, "revert", "--state-dir", state_dir]
                .map(str::to_owned)
                .to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_revert_timer_runs_ctl_with_the_state_dir_as_an_absolute_argument() {
        let t = TransientTimer::revert(
            Path::new("/usr/libexec/kanata-gui/kanata-gui-ctl"),
            Path::new("/home/a b/.local/state/kanata-gui"),
            Duration::from_secs(15),
        )
        .unwrap();
        assert_eq!(t.timer, "kanata-gui-revert.timer");
        assert_eq!(t.service, "kanata-gui-revert.service");
        assert_eq!(t.after, Duration::from_secs(15));
        assert_eq!(t.accuracy, Duration::from_secs(1));
        assert_eq!(
            t.command,
            [
                "/usr/libexec/kanata-gui/kanata-gui-ctl",
                "revert",
                "--state-dir",
                "/home/a b/.local/state/kanata-gui"
            ]
        );
    }

    #[test]
    fn a_relative_path_is_refused() {
        let at = Duration::from_secs(1);
        assert!(TransientTimer::revert(Path::new("kanata-gui-ctl"), Path::new("/s"), at).is_err());
        assert!(TransientTimer::revert(Path::new("/c"), Path::new("state"), at).is_err());
    }
}
