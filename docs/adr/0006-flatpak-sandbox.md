# 0006: What the app can reach from a Flatpak sandbox

Status: accepted, 2026-12-01; amended by [ADR 0009](0009-frontend-identity.md): one Flatpak per frontend, named by its app id, whose finish-args add the shared `kanata-gui` directories and `--own-name` for the background bus name; amended by [ADR 0013](0013-desktop-integrations.md): the keyboard layout is read from every source the desktop serves, and `org.kde.keyboard` and kxkbrc stay; amended by [ADR 0014](0014-privileged-setup.md): the package installs the udev rule, group and module statically, and a one-shot pkexec helper only changes group membership; amended by [ADR 0015](0015-packaging.md): native packages for four distros and the Flatpak are all release artefacts, and the Flatpak is not submitted to Flathub; amended by [ADR 0020](0020-tray-and-desktop-seams.md): the tray adds `--talk-name=org.kde.StatusNotifierWatcher` and the notification when kanata fails `--talk-name=org.freedesktop.Notifications`, the other M4 integrations add nothing.

## Context
The app drives kanata through a systemd user unit, runs the bundled `kanata`, reads its TCP port, sets up `/dev/uinput` access through polkit and reads the KDE keyboard layouts (#9). Whether a Flatpak, and a Flathub one, can do each of these decides how the app is packaged (#8) and how the polkit setup is done (#49).

Flathub's published rules (docs.flathub.org, requirements and linter pages) keep static permissions "to an absolute minimum", make portals mandatory where a suitable one exists, and say "applications that rely on host components or complicated post installation setups for core functionality will not be accepted" (exceptions case by case). Moderators approve permissions separately from the linter.

## Decision
- A Flatpak is technically viable. Its finish-args would be `--share=network`, `--talk-name=org.freedesktop.systemd1`, `--filesystem=xdg-config/systemd:create`, `--talk-name=org.kde.keyboard` and `--filesystem=xdg-config/kxkbrc:ro`, and not `--talk-name=org.freedesktop.Flatpak`; [ADR 0020](0020-tray-and-desktop-seams.md) adds `--talk-name=org.kde.StatusNotifierWatcher` for the tray. The host systemd user unit starts the kanata shipped in the Flatpak's files, so the app needs no `flatpak-spawn --host`.
- The uinput setup (the udev rule and the group) cannot be done from a Flatpak: the polkit policy file has to come from the host in every case. A Flatpak shows the user the host commands to run instead of calling polkit.
- A Flathub Flatpak is expected to be refused, or to need an exception granted case by case. This ADR reads the core function (kanata with `/dev/uinput`) as needing a host setup, which Flathub's rule above excludes; the permissions that would also need review are listed under Evidence.
- Packaging (#8): the primary artefact is a native package (RPM first) that installs the polkit policy and the udev rule; a Flatpak is an optional second artefact from the project's own remote, with the finish-args above.
- Polkit setup (#49): implemented for the native package (a policy and a pkexec-run helper the package installs).
- Caveat: the bundled kanata was exercised only as `--version`, and device access was judged from file permissions; nothing was grabbed.

## Evidence
One throwaway Flatpak (a script and the kanata 1.12.0 binary, KDE runtime 6.11, Flatpak 1.18.6, Fedora, Plasma on Wayland, user install) with each permission added on the `flatpak run` command line.

1. Host systemd user unit.
   - With no permission the sandbox has no `systemctl` or systemd bus, and its `~/.config` is a private tmpfs: a unit written to `~/.config/systemd/user` without a filesystem permission never reached the host.
   - `--filesystem=xdg-config/systemd:create` let the app write unit files into the host's `~/.config/systemd/user`.
   - `--talk-name=org.freedesktop.systemd1` exposed the user manager on the session bus; `gdbus call --session --dest org.freedesktop.systemd1 ... Manager.Reload`, `StartUnit` and `EnableUnitFiles` worked and the host's `systemctl --user` showed the unit running. Without it: `ServiceUnknown`.
   - ExecStart pointing into the Flatpak's files ran on the host: `<home>/.local/share/flatpak/app/<id>/current/active/files/bin/kanata --version`, with the home directory as an absolute path (`/var/lib/flatpak/app/...` for a system install). `/usr/bin/flatpak run --command=kanata <id> --version` also worked. Flatpak exports nothing but the app's command, so no export to the host's PATH is needed.
2. kanata on the host with the devices.
   - `--talk-name=org.freedesktop.Flatpak` made `flatpak-spawn --host id` and `--host <bundled kanata> --version` work; without it: "--host only works when the Flatpak is allowed to talk to org.freedesktop.Flatpak". It is a full sandbox escape, and the Flathub linter grants it "only for Flatpak clients or development apps".
   - On the host `/dev/uinput` is `root:root 0600` and `/dev/input/event*` is `root:input 0660`, so the udev rule and group are needed in every packaging. In the sandbox `--device=input` shows `/dev/input` but not `/dev/uinput`; `--device=all` shows both. The user's supplementary groups survive in the sandbox (shown as `nfsnobody`; a file readable only through the host's `wheel` group was readable inside).
3. TCP port. With a listener on the host's 127.0.0.1, the sandbox got "Connection refused" (its own loopback) and connected with `--share=network`. The permission also gives the app the whole network; the Flathub pages cited do not mention it, and its policy asks for minimal permissions.
4. polkit.
   - The sandbox's `/usr` is the runtime's: no `/usr/share/polkit-1`, no `pkexec`. The host's `/usr/share/polkit-1/actions` is root-owned and not visible.
   - `--system-talk-name=org.freedesktop.PolicyKit1` reached the authority (`EnumerateActions` listed the host's actions), but only actions installed on the host can be checked.
   - Gap: a `CheckAuthorization` call with a made-up subject was refused ("Only trusted callers ... can use CheckAuthorization() for subjects belonging to other identities"); a correct subject (the app's own bus name) was not exercised, as the runtime has no D-Bus client but `gdbus`. This does not change the verdict: the policy file must come from the host in every case.
   - `flatpak-spawn --host pkexec` would need the talk-name of point 2 and a host action all the same.
5. Keyboard layouts. `--talk-name=org.kde.keyboard`: `org.kde.KeyboardLayouts.getLayoutsList` on `/Layouts` returned the layouts (`ServiceUnknown` without it). `--filesystem=xdg-config/kxkbrc:ro`: the file was readable (not visible without it). The Settings portal's `ReadAll` exposes neither.
6. Flathub, per permission, from the cited pages. `--talk-name=org.freedesktop.Flatpak`: granted only to Flatpak clients and development apps. `xdg-config` sub-path permissions (`xdg-config/systemd:create`, `xdg-config/kxkbrc:ro`) and systemd access: the linter has exceptions "granted on sufficient explanation being provided"; not verified against Flathub review. `org.freedesktop.systemd1` and `org.kde.keyboard` are not listed in the cited docs and would be judged by reviewers. `--share=network` and `--device=all` are not exception entries on those pages (the linter only flags redundant device entries).

## Consequences
- Requirement on #8 and #49: the app detects it runs in a Flatpak (`/.flatpak-info`) and then takes the unit's ExecStart from the Flatpak's files path and the uinput setup from a shown host command; the code paths split there.
- Requirement on #8: a unit pointing into the Flatpak's files breaks when the app is uninstalled or moved between user and system installs, so the app rewrites the unit on start.
- The native package stays the supported route; the Flatpak has no polkit but shares the unit and TCP logic.

## Alternatives
- `--talk-name=org.freedesktop.Flatpak` with `flatpak-spawn --host` everywhere: works and is the simplest code, but is a full sandbox escape and is not granted to this kind of app on Flathub.
- Run kanata inside the sandbox with `--device=all`: no dependency on a path into the Flatpak's files, but the unit becomes `flatpak run ...`, it needs the widest device permission and still needs the host udev and group setup.
- Ship only a Flatpak and ask users to do the host setup by hand: runs against Flathub's rule on post-installation setups and gives a worse first run than a package.
