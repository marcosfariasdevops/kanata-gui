//! `kanata-gui-setup`, the one-shot helper that adds the user to the `input` and `uinput` groups or takes them out
//! ([ADR 0014](../../../docs/adr/0014-privileged-setup.md)). The app runs it as `pkexec <PATH> add` or `... remove`; it
//! makes the change with `gpasswd`, prints what it did and exits. Nothing of it stays: no daemon, no file, no bus name.
//!
//! This library holds what the app and the helper share ([`PATH`], [`Verb`], [`Refusal`]'s exit codes) and every
//! decision the helper takes, on texts and values passed in, so each is tested without root. `main.rs` only reads
//! `/proc/self/status`, `/etc/passwd` and `/etc/group` and runs `/usr/bin/gpasswd`.
//!
//! The threat model of ADR 0014, item by item, and what holds it:
//! - **A process of the user's session before setup** can start the helper through pkexec, but the polkit action
//!   (`packaging/common/dev.marcosfarias.KanataGui.policy`) is `auth_admin` for any, inactive and active callers, with no
//!   `_keep`: every run asks for an administrator's password. `scripts/check/install.sh` fails on a policy with other
//!   defaults, and `scripts/check/scripts.sh` tests that it does.
//! - **Another local user** cannot change someone else's membership: the account is the one `PKEXEC_UID` names, never an
//!   argument or another variable ([`caller`], [`verb`]; the tests `the_account_comes_from_pkexec_uid_only` and
//!   `two_verbs_and_no_other_argument`, and `scripts/check/setup.sh`, where `add root` is refused).
//! - **Input to the helper** (arguments, environment, working directory): exactly one argument, `add` or `remove`
//!   ([`verb`]); `PKEXEC_UID` must be a plain decimal number, not 0, of exactly one `/etc/passwd` entry whose name is
//!   a safe login name ([`caller`]: `refused_for_a_pkexec_uid_that_is_not_one_account`,
//!   `refused_for_an_account_whose_name_gpasswd_would_misread`); the effective user must be root and `PKEXEC_UID` set
//!   (`refused_when_not_started_by_pkexec`). The groups are two constants ([`GROUPS`]), never created or deleted
//!   (`add_creates_no_group_and_changes_nothing_when_one_is_missing`, `remove_takes_out_of_the_groups_and_leaves_them`).
//!   `gpasswd` runs by its absolute path, with an empty environment, `/` as its working directory and no standard
//!   input: nothing the caller set reaches it (`scripts/check/setup.sh` puts a `gpasswd` on `PATH` and checks it never
//!   runs). Every refused call of the binary is run there too, and checked to leave `/etc/group` as it was.
//! - **Out of scope** (an administrator, root, the package's integrity, a user already in `input`): nothing to hold.

use std::fmt;

/// Where the package installs the helper; the polkit action is bound to this path.
pub const PATH: &str = "/usr/libexec/kanata-gui/kanata-gui-setup";

/// The polkit action the helper runs under.
pub const ACTION: &str = "dev.marcosfarias.KanataGui.setup";

/// The groups the helper adds the user to or takes them out of: `input` reads the keyboards, `uinput` (the package's,
/// through sysusers) types through `/dev/uinput`.
pub const GROUPS: [&str; 2] = ["input", "uinput"];

/// What the helper is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// Put the user in both groups.
    Add,
    /// Take the user out of both groups; the groups stay.
    Remove,
}

impl Verb {
    /// The word on the helper's command line.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
        }
    }
}

/// Why the helper changed nothing; each is an exit code of its own, so the app tells them apart without reading the
/// helper's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not exactly one argument, `add` or `remove`.
    Usage,
    /// Not started by pkexec: the effective user is not root, or `PKEXEC_UID` is not set.
    NotPkexec,
    /// `PKEXEC_UID` is not a plain number, is 0, names no account or more than one, or an account whose name is not a
    /// safe login name.
    Caller,
    /// A group to add the user to does not exist; the package creates `uinput` and the system `input`.
    NoGroup,
    /// `/proc/self/status`, `/etc/passwd` or `/etc/group` could not be read.
    Unreadable,
    /// `gpasswd` failed; the groups before it may have changed.
    Gpasswd,
}

impl Refusal {
    const ALL: [Self; 6] = [
        Self::Usage,
        Self::NotPkexec,
        Self::Caller,
        Self::NoGroup,
        Self::Unreadable,
        Self::Gpasswd,
    ];

    /// The helper's exit code. 0 and 1 are left out (success and a generic failure), 101 (a Rust panic's), and 126 and
    /// 127, which pkexec uses for itself.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Usage => 2,
            Self::NotPkexec => 3,
            Self::Caller => 4,
            Self::NoGroup => 5,
            Self::Unreadable => 6,
            Self::Gpasswd => 7,
        }
    }

    /// The refusal an exit code stands for.
    #[must_use]
    pub fn from_code(code: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|r| i32::from(r.code()) == code)
    }
}

/// A refusal and what the helper prints about it, in English for whoever ran it in a terminal; the app shows its own
/// words for the [`Refusal`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub refusal: Refusal,
    pub detail: String,
}

impl Refused {
    fn new(refusal: Refusal, detail: impl Into<String>) -> Self {
        Self {
            refusal,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

/// The verb of the helper's arguments, the program's name left out: exactly one, `add` or `remove`, as bytes.
///
/// # Errors
/// [`Refusal::Usage`] for anything else.
pub fn verb<A: AsRef<[u8]>>(args: &[A]) -> Result<Verb, Refused> {
    match args {
        [one] if one.as_ref() == b"add" => Ok(Verb::Add),
        [one] if one.as_ref() == b"remove" => Ok(Verb::Remove),
        _ => Err(Refused::new(
            Refusal::Usage,
            "usage: pkexec /usr/libexec/kanata-gui/kanata-gui-setup add|remove",
        )),
    }
}

/// The effective user id from the text of `/proc/self/status` (its `Uid:` line: real, effective, saved, filesystem).
#[must_use]
pub fn effective_uid(proc_status: &str) -> Option<u32> {
    proc_status
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().nth(1))
        .and_then(|u| u.parse().ok())
}

/// The account that called pkexec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub uid: u32,
    pub name: String,
}

/// A login name the helper passes to `gpasswd`: what `useradd` accepts by default, so it never starts with `-` and
/// holds nothing `gpasswd` or `/etc/group` would read otherwise (`:`, `,`, a blank, a newline).
fn safe_name(name: &str) -> bool {
    let body = name.strip_suffix('$').unwrap_or(name);
    let mut chars = body.chars();
    name.len() <= 256
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        && !body.chars().all(|c| c.is_ascii_digit())
}

/// The account to change, from `euid` (the helper's effective user id, from [`effective_uid`]), the value of
/// `PKEXEC_UID` (`None` when unset) and the text of `/etc/passwd`. Only `/etc/passwd` is read: an account that comes
/// from NSS alone (sssd, LDAP) is refused, as `gpasswd` edits `/etc/group` only.
///
/// # Errors
/// [`Refusal::NotPkexec`] when `euid` is not 0 or `PKEXEC_UID` is unset; [`Refusal::Caller`] when it is not a plain
/// decimal number, is 0, or names no entry, more than one, or one whose name is not a safe login name.
pub fn caller(
    euid: Option<u32>,
    pkexec_uid: Option<&[u8]>,
    etc_passwd: &str,
) -> Result<Caller, Refused> {
    if euid != Some(0) {
        return Err(Refused::new(
            Refusal::NotPkexec,
            "not running as root: start it through pkexec",
        ));
    }
    let Some(raw) = pkexec_uid else {
        return Err(Refused::new(
            Refusal::NotPkexec,
            "PKEXEC_UID is not set: start it through pkexec",
        ));
    };
    // why: u32's parser takes a leading +, which pkexec never writes; only digits are a uid here
    let uid = (!raw.is_empty() && raw.len() <= 10 && raw.iter().all(u8::is_ascii_digit))
        .then(|| std::str::from_utf8(raw).ok()?.parse::<u32>().ok())
        .flatten()
        .ok_or_else(|| Refused::new(Refusal::Caller, "PKEXEC_UID is not a user id"))?;
    if uid == 0 {
        return Err(Refused::new(
            Refusal::Caller,
            "PKEXEC_UID is root's: root needs no group to use the keyboard",
        ));
    }
    // name:password:uid:gid:gecos:home:shell
    let mut names = etc_passwd.lines().filter_map(|line| {
        let mut f = line.split(':');
        let name = f.next()?;
        f.next()?;
        (f.next()? == uid.to_string()).then_some(name)
    });
    let name = match (names.next(), names.next()) {
        (Some(name), None) => name,
        (None, _) => {
            return Err(Refused::new(
                Refusal::Caller,
                format!("no account in /etc/passwd has the user id {uid}"),
            ));
        }
        (Some(_), Some(_)) => {
            return Err(Refused::new(
                Refusal::Caller,
                format!("more than one account in /etc/passwd has the user id {uid}"),
            ));
        }
    };
    // why: gpasswd finds the account by its name, and getpwnam takes the first line with it: a second line of the same
    // name with another uid would make gpasswd change an account other than the caller's
    let first_uid = etc_passwd.lines().find_map(|line| {
        let mut f = line.split(':');
        (f.next()? == name).then(|| f.nth(1))?
    });
    if first_uid != Some(uid.to_string().as_str()) {
        return Err(Refused::new(
            Refusal::Caller,
            format!("the name of user id {uid} belongs to another account first in /etc/passwd"),
        ));
    }
    if !safe_name(name) {
        return Err(Refused::new(
            Refusal::Caller,
            format!("the account of user id {uid} has a name gpasswd is not given"),
        ));
    }
    Ok(Caller {
        uid,
        name: name.to_owned(),
    })
}

/// What the helper does with one group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Run `gpasswd` with this flag (`-a` or `-d`) on the group.
    Change {
        group: &'static str,
        flag: &'static str,
    },
    /// Nothing to do: the user already is in the group (add) or is not (remove).
    Already { group: &'static str },
    /// The group does not exist, so the user is not in it (remove only).
    NoGroup { group: &'static str },
}

/// Whether `user` is listed in the group `group` of the text of `/etc/group`; `None` when there is no such group.
/// The first line with the name counts, as for `getgrnam`. A user whose primary group it is, and nothing more, is
/// not listed.
#[must_use]
pub fn member(etc_group: &str, group: &str, user: &str) -> Option<bool> {
    // name:password:gid:member,member
    etc_group.lines().find_map(|line| {
        let mut f = line.split(':');
        (f.next()? == group).then(|| {
            let members = f.nth(2).unwrap_or("");
            !user.is_empty() && members.split(',').any(|m| m == user)
        })
    })
}

/// What `verb` does for `user` in each of [`GROUPS`], given the text of `/etc/group` before it acts.
///
/// # Errors
/// [`Refusal::NoGroup`] when adding and a group is missing: nothing is changed then, not even the group that exists.
pub fn plan(verb: Verb, user: &str, etc_group: &str) -> Result<Vec<Step>, Refused> {
    GROUPS
        .into_iter()
        .map(|group| match (verb, member(etc_group, group, user)) {
            (Verb::Add, None) => Err(Refused::new(
                Refusal::NoGroup,
                format!(
                    "there is no group {group}: it comes with the package kanata-gui-common (sysusers) or the system; nothing was changed"
                ),
            )),
            (Verb::Add, Some(false)) => Ok(Step::Change { group, flag: "-a" }),
            (Verb::Remove, Some(true)) => Ok(Step::Change { group, flag: "-d" }),
            (Verb::Add, Some(true)) | (Verb::Remove, Some(false)) => Ok(Step::Already { group }),
            (Verb::Remove, None) => Ok(Step::NoGroup { group }),
        })
        .collect()
}

/// What the helper prints for a step it took or skipped.
#[must_use]
pub fn report(verb: Verb, user: &str, step: &Step) -> String {
    match (verb, step) {
        (Verb::Add, Step::Change { group, .. }) => format!("{user} added to {group}"),
        (Verb::Remove, Step::Change { group, .. }) => format!("{user} taken out of {group}"),
        (Verb::Add, Step::Already { group }) => format!("{user} already is in {group}"),
        (Verb::Remove, Step::Already { group }) => format!("{user} is not in {group}"),
        (_, Step::NoGroup { group }) => {
            format!("there is no group {group}, so {user} is not in it")
        }
    }
}

/// The last line the helper prints once it changed something: a running session keeps its groups.
pub const RELOGIN: &str = "log out and back in for the change to reach your session";

#[cfg(test)]
mod tests;
