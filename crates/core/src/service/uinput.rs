//! Whether the session can use /dev/uinput, for the "log out and back in" case.
//!
//! After the setup (#14) adds the user to the group that owns /dev/uinput, the running session keeps its old group
//! list until the next login. The group database already lists the user; `/proc/self/status` does not yet list the
//! group. Both texts and the group id come in as values.

/// What the group database and the session say about the uinput group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UinputAccess {
    /// The session has the group.
    Ready,
    /// The user is in the group per the database, but this session started before that: log out and back in.
    NeedsRelogin {
        /// The group's name.
        group: String,
    },
    /// The user is not in the group; the setup (#14) is what is missing.
    NotMember,
}

fn session_gids(proc_status: &str) -> Vec<u32> {
    proc_status
        .lines()
        .find_map(|l| l.strip_prefix("Groups:"))
        .map_or_else(Vec::new, |rest| {
            rest.split_whitespace()
                .filter_map(|g| g.parse().ok())
                .collect()
        })
}

/// Decides from `uinput_gid` (the group id owning /dev/uinput), the `user` name, the text of `/proc/self/status`
/// and the text of `/etc/group`.
/// Only `/etc/group` is read: a group that comes from NSS alone (sssd, LDAP) is not seen, so such a user is reported as
/// [`UinputAccess::NotMember`]. An empty `user` is never a member.
#[must_use]
pub fn uinput_access(
    uinput_gid: u32,
    user: &str,
    proc_status: &str,
    etc_group: &str,
) -> UinputAccess {
    if session_gids(proc_status).contains(&uinput_gid) {
        return UinputAccess::Ready;
    }
    if user.is_empty() {
        return UinputAccess::NotMember;
    }
    // name:password:gid:member,member
    let in_database = etc_group.lines().find_map(|line| {
        let mut f = line.split(':');
        let name = f.next()?;
        f.next()?;
        let gid: u32 = f.next()?.parse().ok()?;
        let members = f.next().unwrap_or("");
        (gid == uinput_gid && members.split(',').any(|m| m == user)).then(|| name.to_owned())
    });
    match in_database {
        Some(group) => UinputAccess::NeedsRelogin { group },
        None => UinputAccess::NotMember,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUPS: &str = "root:x:0:\nuinput:x:986:alice,bob\ninput:x:104:carol\n";

    fn status(groups: &str) -> String {
        format!("Name:\tkanata-gui\nUid:\t1000\t1000\t1000\t1000\nGroups:\t{groups}\n")
    }

    #[test]
    fn session_with_the_group_is_ready() {
        assert_eq!(
            uinput_access(986, "alice", &status("10 986 1000"), GROUPS),
            UinputAccess::Ready
        );
    }

    #[test]
    fn database_has_the_user_but_the_session_does_not() {
        assert_eq!(
            uinput_access(986, "alice", &status("10 1000"), GROUPS),
            UinputAccess::NeedsRelogin {
                group: "uinput".into()
            }
        );
    }

    #[test]
    fn user_not_in_the_group() {
        assert_eq!(
            uinput_access(986, "carol", &status("1000"), GROUPS),
            UinputAccess::NotMember
        );
        assert_eq!(uinput_access(986, "alice", "", ""), UinputAccess::NotMember);
        // an empty name must not match the empty member list of a group
        assert_eq!(
            uinput_access(986, "", &status("1000"), "uinput:x:986:\n"),
            UinputAccess::NotMember
        );
    }
}
