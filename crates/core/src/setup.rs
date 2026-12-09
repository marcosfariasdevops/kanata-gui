//! Asking for the keyboard access ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)): the setup helper,
//! `kanata-gui-setup`, run through pkexec. The helper and this side share the path, the verbs and the exit codes
//! (the `kanata-gui-setup` crate). Whether the account is in the groups is [`crate::service::uinput_access`]'s.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub use kanata_gui_setup::{ACTION, PATH as HELPER, Refusal, Verb};

use crate::text::Message;

/// pkexec, by its absolute path.
pub const PKEXEC: &str = "/usr/bin/pkexec";

/// pkexec's own exit code when the user dismissed its prompt, and also when it could not run the program.
const DISMISSED: i32 = 126;
/// pkexec's own exit code when the caller is not authorized, or the prompt could not be shown.
const NOT_AUTHORIZED: i32 = 127;

/// How a run of the helper ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The helper did what the verb asks (or found it done).
    Done(Verb),
    /// The user closed the password prompt.
    Dismissed,
    /// polkit did not allow it, or no prompt could be shown.
    NotAuthorized,
    /// The helper or pkexec is not there.
    NotInstalled,
    /// A group to add the user to does not exist.
    NoGroup,
    /// Anything else, with what the helper or pkexec printed.
    Failed(String),
    /// The app runs in a Flatpak and cannot ask polkit ([ADR 0006](../../../docs/adr/0006-flatpak-sandbox.md)): the
    /// user runs these commands on the host.
    OnHost(Vec<String>),
    /// As [`Outcome::OnHost`], for taking the access back: the user runs these commands on the host.
    OnHostRemoval(Vec<String>),
}

impl Outcome {
    /// What the user reads.
    #[must_use]
    pub fn message(&self) -> Message {
        match self {
            Self::Done(Verb::Add) => Message::SetupAdded,
            Self::Done(Verb::Remove) => Message::SetupRemoved,
            Self::Dismissed => Message::SetupDismissed,
            Self::NotAuthorized => Message::SetupNotAuthorized,
            Self::NotInstalled => Message::SetupNotInstalled,
            Self::NoGroup => Message::SetupNoGroup,
            Self::Failed(detail) => Message::SetupFailed {
                detail: detail.clone(),
            },
            Self::OnHost(commands) => Message::SetupOnHost {
                commands: commands.join("\n"),
            },
            Self::OnHostRemoval(commands) => Message::SetupRemovalOnHost {
                commands: commands.join("\n"),
            },
        }
    }
}

/// How a run of `pkexec <HELPER> <verb>` ended, from its exit code (`None` when a signal ended it) and what it
/// wrote on standard error.
#[must_use]
pub fn outcome(verb: Verb, code: Option<i32>, stderr: &str) -> Outcome {
    let said = || {
        let last = stderr.lines().rev().find(|l| !l.trim().is_empty());
        last.unwrap_or_default().trim().to_owned()
    };
    match code {
        Some(0) => Outcome::Done(verb),
        // why: pkexec says which in its message ("Request dismissed"); a 126 without it is a program it could not run
        Some(DISMISSED) if stderr.contains("dismissed") => Outcome::Dismissed,
        Some(NOT_AUTHORIZED) => Outcome::NotAuthorized,
        Some(code) => match Refusal::from_code(code) {
            Some(Refusal::NoGroup) => Outcome::NoGroup,
            Some(_) => Outcome::Failed(said()),
            None => Outcome::Failed(format!("exit {code}: {}", said())),
        },
        None => Outcome::Failed(format!("ended by a signal: {}", said())),
    }
}

/// Runs `pkexec <HELPER> <verb>` and waits for it: polkit's agent asks for an administrator's password meanwhile, so
/// this blocks for as long as the user takes. Call it off the UI thread.
#[must_use]
pub fn run(verb: Verb) -> Outcome {
    let runnable = |path: &str| {
        fs::metadata(Path::new(path))
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if !runnable(PKEXEC) || !runnable(HELPER) {
        return Outcome::NotInstalled;
    }
    match Command::new(PKEXEC)
        .arg(HELPER)
        .arg(verb.as_str())
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) => outcome(
            verb,
            out.status.code(),
            &String::from_utf8_lossy(&out.stderr),
        ),
        Err(e) => Outcome::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkexecs_codes_and_the_helpers_are_told_apart() {
        assert_eq!(outcome(Verb::Add, Some(0), ""), Outcome::Done(Verb::Add));
        assert_eq!(
            outcome(Verb::Remove, Some(0), ""),
            Outcome::Done(Verb::Remove)
        );
        assert_eq!(
            outcome(
                Verb::Add,
                Some(126),
                "Error executing command as another user: Request dismissed"
            ),
            Outcome::Dismissed
        );
        assert_eq!(
            outcome(
                Verb::Add,
                Some(127),
                "Error executing command as another user: Not authorized"
            ),
            Outcome::NotAuthorized
        );
        assert_eq!(
            outcome(Verb::Add, Some(i32::from(Refusal::NoGroup.code())), "x"),
            Outcome::NoGroup
        );
        assert_eq!(
            outcome(
                Verb::Add,
                Some(i32::from(Refusal::Gpasswd.code())),
                "kanata-gui-setup: /usr/bin/gpasswd -a alice uinput failed: exit status: 3\n\n"
            ),
            Outcome::Failed(
                "kanata-gui-setup: /usr/bin/gpasswd -a alice uinput failed: exit status: 3".into()
            )
        );
        assert_eq!(
            outcome(Verb::Add, Some(99), "odd"),
            Outcome::Failed("exit 99: odd".into())
        );
        assert_eq!(
            outcome(Verb::Add, None, ""),
            Outcome::Failed("ended by a signal: ".into())
        );
    }

    #[test]
    fn a_126_that_is_no_dismissed_prompt_is_a_failure() {
        // pkexec could not run the helper
        assert!(matches!(
            outcome(
                Verb::Add,
                Some(126),
                "Error executing command as another user: cannot run program"
            ),
            Outcome::Failed(_)
        ));
    }

    #[test]
    fn each_outcome_has_its_words() {
        assert_eq!(Outcome::Done(Verb::Add).message(), Message::SetupAdded);
        assert_eq!(Outcome::Done(Verb::Remove).message(), Message::SetupRemoved);
        assert_eq!(
            Outcome::OnHost(vec!["a".into(), "b".into()]).message(),
            Message::SetupOnHost {
                commands: "a\nb".into()
            }
        );
    }

    #[test]
    fn the_helper_is_where_the_package_puts_it() {
        assert_eq!(HELPER, "/usr/libexec/kanata-gui/kanata-gui-setup");
        assert_eq!(ACTION, format!("{}.setup", crate::about::ID_PREFIX));
    }
}
