//! `kanata-gui-ctl`, the program the revert timer runs ([ADR 0012](../../../docs/adr/0012-revert-outlives-the-app.md)):
//! `kanata-gui-ctl revert --state-dir <dir>` puts back the config a pending record holds, through
//! [`kanata_gui_core::revert::revert`], on the instance the record names (a version 1 record, from before
//! [ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md), is the single unit's). It takes no other verb and reads nothing from the environment but the session bus's
//! address, which the user manager gives its services: the manager's environment is not the session's, so the
//! directory comes as an absolute argument. With no record it does nothing and exits 0; a failed
//! step exits 1 with the reason on stderr, which reaches the journal, and leaves the record for the next session.

use std::env;
use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use kanata_gui_core::kanata::tcp::{TcpLink, Timing};
use kanata_gui_core::revert::{self, Reverted, Waits};
use kanata_gui_core::sandbox::Sandbox;
use kanata_gui_core::service::dbus::DbusSystemd;

/// The exit code of a command line it does not take.
const USAGE: u8 = 2;

/// The state directory from `revert --state-dir <dir>`, or the reason the arguments are not that.
fn state_dir(args: &[OsString]) -> Result<PathBuf, String> {
    let [verb, flag, dir] = args else {
        return Err(usage());
    };
    if verb != "revert" || flag != "--state-dir" {
        return Err(usage());
    }
    let dir = PathBuf::from(dir);
    if !dir.is_absolute() {
        return Err(format!(
            "the state directory {} is not absolute",
            dir.display()
        ));
    }
    Ok(dir)
}

fn usage() -> String {
    "usage: kanata-gui-ctl revert --state-dir <absolute dir>".to_owned()
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let dir = match state_dir(&args) {
        Ok(dir) => dir,
        Err(reason) => {
            eprintln!("kanata-gui-ctl: {reason}");
            return ExitCode::from(USAGE);
        }
    };
    // why: the program runs on the host, from the user manager, also for a Flatpak's session (ADR 0012)
    let systemd = DbusSystemd::new(Sandbox::None);
    let connect =
        |port| TcpLink::connect(SocketAddr::from(([127, 0, 0, 1], port)), Timing::default());
    match revert::revert(&dir, &systemd, connect, &Waits::default()) {
        Ok(Reverted::NothingPending) => {
            println!("kanata-gui-ctl: no change is pending in {}", dir.display());
            ExitCode::SUCCESS
        }
        Ok(Reverted::Reverted) => {
            println!("kanata-gui-ctl: the previous config is back");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("kanata-gui-ctl: the revert failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn revert_takes_an_absolute_state_dir() {
        assert_eq!(
            state_dir(&args(&[
                "revert",
                "--state-dir",
                "/home/u/.local/state/kanata-gui"
            ])),
            Ok(PathBuf::from("/home/u/.local/state/kanata-gui"))
        );
    }

    #[test]
    fn anything_else_is_refused() {
        for words in [
            &[][..],
            &["revert"],
            &["revert", "--state-dir"],
            &["keep", "--state-dir", "/s"],
            &["revert", "--dir", "/s"],
            &["revert", "--state-dir", "/s", "extra"],
        ] {
            assert_eq!(state_dir(&args(words)), Err(usage()), "{words:?}");
        }
        assert!(
            state_dir(&args(&["revert", "--state-dir", "state"]))
                .unwrap_err()
                .contains("not absolute")
        );
    }
}
