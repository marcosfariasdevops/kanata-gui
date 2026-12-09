# 0014: Privileged setup: package files for the static parts, one pkexec helper for group membership, no root code at runtime

Status: accepted, 2026-12-08. Builds on [ADR 0003](0003-drive-kanata.md) (the app drives a user unit and never runs as root) and [ADR 0006](0006-flatpak-sandbox.md) (what a Flatpak can do about the setup). Amends [ADR 0006](0006-flatpak-sandbox.md): its "a policy and a pkexec-run helper the package installs" becomes the split below. Refines [ADR 0007](0007-user-unit-and-foreign-kanata.md): the "log out and back in" case it reports is the end of the helper's run. #49 asked for it.

## Context
kanata needs two kinds of access that an ordinary user does not have. It reads keystrokes from `/dev/input/event*` (`root:input`, 0660) and it injects them through `/dev/uinput` (`root:root`, 0600 until a rule changes it). Upstream's setup is five manual steps: create a `uinput` group, add the user to `input` and `uinput`, load the module, write a udev rule, log out and back in ([setup-linux.md at the pinned tag](https://github.com/jtroo/kanata/blob/v1.12.0/docs/setup-linux.md)). The app turns this into a first-run step (#14, #63) and must keep [AGENTS.md](../../AGENTS.md)'s rule: privileged setup goes through polkit, never by running the GUI as root.

usbguard-gui wrote its threat model after its helper existed. its ADR 0019 (authorize before reading the daemon) then changed the order of the helper's checks, and its helper (its ADR 0007, the protect helper) was a root daemon on the system bus because it had long-lived work. Here the threat model comes first, and nothing needs a daemon: most of the setup is static files a package installs, and the only runtime act is a membership change that happens once.

## Threat model
What is protected, and from whom.
- **Assets.** What the user types (everything `input` can read), and the power to type as the user, or into any other session, including a login screen or a terminal where root is logged in (everything `uinput` can do: `/dev/uinput` is global, not per seat).
- **Who has the power.** Any process of a user who is in `input`: it reads every keystroke of every keyboard, whatever program has focus. Any process of a member of `uinput` injects keystrokes. This is how kanata works and cannot be narrowed by a group. The app says so before it asks for the change, and the docs say so. The cost is accepted because remapping needs it.
- **Attacker 1: a process in the user's session before setup** (malware, a compromised program). It has the user's rights and no keyboard access. It must not gain the group membership, or a membership for another account, without an administrator's password. It can start the helper through pkexec, but the prompt appears on the user's screen and asks for an administrator's authentication; it cannot answer it.
- **Attacker 2: another local user.** Must not be added to a group, nor add anyone else. The helper changes only the account that called pkexec, whatever arguments it gets.
- **Attacker 3: input to the helper.** Environment, arguments and the working directory are chosen by the caller. The helper trusts none of them, apart from the user id that pkexec itself sets.
- **Out of scope.** An administrator (can do all of this by hand); root; the integrity of the package and its build ([ADR 0016](0016-reproducible-offline-builds.md)); an attacker who already is in `input` (nothing to take).

## Decision

### The static parts are installed by the package
`kanata-gui-common` ([ADR 0015](0015-packaging.md)) installs, as ordinary package files, so no root code runs for them:
- The udev rule, in an app-named file under `/usr/lib/udev/rules.d/`: `KERNEL=="uinput", MODE="0660", GROUP="uinput", OPTIONS+="static_node=uinput"`. This is upstream's rule. The numeric prefix is chosen in #58 so it sorts before the rules that read `GROUP`.
- The `uinput` group, through a `sysusers.d` entry under `/usr/lib/sysusers.d/`. The package manager's sysusers hook creates it; the group is a system group and is never removed by anything in this app.
- The `uinput` module, loaded at boot through an entry under `/usr/lib/modules-load.d/`.
- The helper's polkit policy and the helper itself (below).

`input` is a group every systemd distribution already has; the package does not create it.

A rule file is read as soon as it is installed, but `/dev/uinput` keeps its old owner and mode until udev handles an event for it, which would be the next boot. So the package's own install script (the `%post` of the rpm, the postinst of the deb, the `.install` file of the Arch package, all written by scripts/package/native.sh) loads the `uinput` module and replays the device's event, `udevadm trigger --subsystem-match=misc --sysname-match=uinput`, when `/run/udev` exists (a container has no udevd) and never fails the install. It runs as root like the rest of the package's scripts and changes nothing the rule did not already ask for; the first-run page needs no reboot notice for it (#131).

The udev rule gives the group, not the user, access. Installing the package therefore gives nobody access to any keyboard; a user is still without it until the helper adds them.

### The one privileged act at runtime: group membership
- The app adds the user to `input` and `uinput`, and removes them, through a one-shot helper, `kanata-gui-setup` (installed as /usr/libexec/kanata-gui/kanata-gui-setup, beside `kanata-gui-ctl` and the bundled kanata; source in crates/setup, written in #14). The app runs it as `pkexec /usr/libexec/kanata-gui/kanata-gui-setup add` or `... remove`.
- The helper has its own polkit action, `dev.marcosfarias.KanataGui.setup`, bound to that path with `org.freedesktop.policykit.exec.path`. All three defaults are `auth_admin`: `allow_any`, `allow_inactive` and `allow_active`. There is no `allow_active=yes` and no `auth_admin_keep`: every add and every remove asks for an administrator's authentication, and nothing is cached. An administrator can change the defaults with a polkit rule like any other action.
- It is not a daemon. It starts, makes the change, prints the result and exits. Root keeps nothing afterwards: no process, no file, no bus name.
- Its rules, kept from usbguard-gui's helper:
  - The user comes from `PKEXEC_UID` only (the variable pkexec sets from the real caller; no argument, no `USER`, no `SUDO_USER`, no `HOME`). It is refused when unset, not a number, 0, or not in the passwd database. The helper is also refused when it was not started by pkexec (the effective uid is not 0, or `PKEXEC_UID` is missing).
  - Two fixed verbs, `add` and `remove`, and no other arguments: any other call exits with an error and changes nothing.
  - The groups are two constants, `input` and `uinput`. An absent group is reported, never created; the package owns `uinput`.
  - Fixed absolute paths for everything it runs (`/usr/bin/gpasswd -a` and `-d`; a `PATH` is never searched), run with an empty environment. gpasswd, not `usermod -aG`, because it names one group and one user and has no form that replaces the user's whole group list.
  - No Qt and no GUI toolkit, and as few dependencies as it can have, so the code that runs as root is small enough to read.
  - Never `groupdel`. Removing a membership leaves the groups in place.
  - Idempotent: adding a user already in the group, or removing one who is not, is a success with a note. It reads `/etc/group` before it acts.
  - It ends with "log out and back in": a running session keeps its group list, and kanata cannot start until the next login ([ADR 0007](0007-user-unit-and-foreign-kanata.md) shows that state until then).
- Removal is the helper's `remove` verb (#14). The settings page that offers it is #63. The membership the user had in `input` before the app is not tracked: `remove` takes the user out of both groups, and the page says so before it asks.

### Say it plainly
The first-run page and the docs state that membership of `input` lets every process of the user read every keystroke, and that `uinput` lets them inject keystrokes. The prompt text of the polkit action says what the helper does. The page offers the removal as clearly as the setup.

### Flatpak
A Flatpak cannot install the static files or a polkit action ([ADR 0006](0006-flatpak-sandbox.md)). The static parts and the helper come from the host (the `kanata-gui-common` package, or by hand), and the Flatpak shows the host commands: the package to install, or upstream's manual steps when it is absent. It never calls pkexec, polkit or `flatpak-spawn --host`.

### Who writes what
- #58: the static files (udev rule, sysusers entry, modules-load entry) in the package.
- #14: the helper and its polkit policy.
- #63: the page that offers the setup and the removal, and the removal's wording.

## Consequences
- No root code runs unless the user has asked for the one-time change, and then only for the length of one command.
- Installing the package changes device ownership of `/dev/uinput` for the members of `uinput` only; before the helper has run, nobody is a member.
- A user who is in the groups already (set up by hand following upstream's page) is recognised from `/etc/group` and the session, and the helper has nothing to do.
- The membership applies from the next login. This is the price of using groups; it is shown, not hidden.
- It asks every time because a lasting change to who may read the keyboard should need an administrator's password; it is not a service because nothing needs one.
- A distribution without a sysusers hook (rare) needs the group created by hand; the package scripts of #58 cover the supported ones.

## Alternatives considered
- **A `uaccess` tag.** It needs no group and no logout, but installing the package would give every user at the seat read access to all keyboards, which systemd avoids on purpose for input devices (it tags only what is meant for the seat's user, not raw keyboards). It also gives no way to take the access back per user.
- **A D-Bus-activated root helper, as in usbguard-gui.** There the daemon's work is repeated and unattended (ending a pause, locking on screen lock), so a helper that stays reachable was needed. Here nothing long-lived needs root; a service would add a bus policy, activation file and a standing attack surface for one command.
- **`allow_active=yes` or `auth_admin_keep`.** It would let any process in the active session change group membership without a password, or after one. The point of the prompt is that session code cannot.
- **Setup in the package's post-install script.** The package does not know which user should get access.
- **A polkit rule that lets the app run `usermod` directly.** polkit sees the command, not what the caller passes it, so it cannot limit the call to the caller's own account.
- **Running the GUI or kanata as root, or a system unit.** Against [AGENTS.md](../../AGENTS.md) and [ADR 0003](0003-drive-kanata.md).
