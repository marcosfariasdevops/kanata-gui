# 0006: What the app can reach from a Flatpak sandbox

Status: accepted, 2026-12-01.

## Context
The app drives kanata through a systemd user unit, runs the bundled `kanata`, reads its TCP port, sets up `/dev/uinput` access through polkit and reads the KDE keyboard layouts (see issue 9). Whether a Flatpak, and a Flathub one, can do each of these decides how the app is packaged.

Every point was probed with a throwaway Flatpak (app id `dev.marcosfarias.KanataGuiProbe`, a shell script and the kanata 1.12.0 release binary in `/app/bin`, built with `flatpak run org.flatpak.Builder` against `org.kde.Platform//6.11`; Flatpak 1.18.6, Fedora, Plasma on Wayland, user install). The probe's finish-args were only `--share=ipc`; each permission under test was added on the command line of `flatpak run`, so a result names exactly the permission that made it work. No input device was opened and kanata never grabbed anything: device access was judged from file permissions, and kanata ran only as `--version`. The probe app, its test units and its data are removed.

Flathub's published rules (docs.flathub.org: requirements and linter pages) say static permissions must be kept "to an absolute minimum", that portals are mandatory where a suitable one exists, and that "applications that rely on host components or complicated post installation setups for core functionality will not be accepted" (exceptions case by case). Moderators approve permissions separately from the linter.

## Decision
Findings per point (command shown after `flatpak run` with `--command=sh <id> -c` omitted).

1. Install and control a host systemd user unit: works with two permissions.
   - Without them the sandbox has no `systemctl`, no systemd bus, and its `~/.config` is a private tmpfs: a unit written to `~/.config/systemd/user` with only a bus permission never reached the host (verified).
   - `--filesystem=xdg-config/systemd:create` lets the app write unit files into the host's `~/.config/systemd/user`.
   - `--talk-name=org.freedesktop.systemd1` exposes the user manager on the session bus; `gdbus call --session --dest org.freedesktop.systemd1 ... Manager.Reload`, `StartUnit`, `EnableUnitFiles` all worked from inside, and the host's `systemctl --user` showed the unit running. Without the permission the call fails with `ServiceUnknown`.
   - ExecStart can point at a binary inside the Flatpak's files: `ExecStart=<home>/.local/share/flatpak/app/<id>/current/active/files/bin/kanata --version`, with the home directory written out as an absolute path, ran on the host (`/var/lib/flatpak/app/...` for a system install). `ExecStart=/usr/bin/flatpak run --command=kanata <id> --version` also worked and runs the binary sandboxed. The first runs unsandboxed with the user's own permissions, which is what uinput needs; its cost is that the unit breaks if the app is uninstalled, and the path differs between user and system installs. No export to the host's PATH is needed (Flatpak exports only the app's command).
   - Flathub: the linter has an exception, finish-args-systemd-filesystem-access, "granted on sufficient explanation being provided"; `xdg-config/...:create` falls under finish-args-arbitrary-xdg-config-mode-access, the same wording. Talking to `org.freedesktop.systemd1` is not listed on either page, so it would be judged by the moderators (not verified).

2. Run the bundled kanata on the host with `/dev/uinput` and the input devices:
   - From the sandbox: `--talk-name=org.freedesktop.Flatpak` makes `flatpak-spawn --host` work (`flatpak-spawn --host id` and `--host <path to the bundled kanata> --version` ran on the host); without it: "--host only works when the Flatpak is allowed to talk to org.freedesktop.Flatpak". It is a full sandbox escape. Flathub grants it "only for Flatpak clients or development apps" (finish-args-flatpak-talk-name), so a Flathub app cannot use it.
   - It is not needed: point 1's unit starts the kanata from the Flatpak's files on the host, outside the sandbox.
   - If kanata ran inside the sandbox instead: `--device=input` shows `/dev/input` but not `/dev/uinput`; `--device=all` shows both. Neither changes ownership: on the host `/dev/uinput` is `root:root 0600` and `/dev/input/event*` `root:input 0660`, so the udev rule and group that issue 49 sets up are required in every packaging. The user's supplementary groups survive in the sandbox (displayed as `nfsnobody`, but a file readable only through the host's `wheel` group was readable inside), so group-based access would work.
   - Flathub: `--device=all` is a documented permission (the linter flags redundant device entries); it is not what blocks Flathub, point 4 is.

3. Reach kanata's TCP port on the host's localhost: needs `--share=network`.
   - A listener on the host's 127.0.0.1:47123: connecting from the sandbox gave "Connection refused" without it (the sandbox has its own loopback) and connected with `--share=network`.
   - It also gives the app the whole network. Flathub does not list `--share=network` as an exception, but its policy asks for minimal permissions; a local-only TCP client is a weaker case than an app that needs the internet. Not verified with a moderator.

4. Ask polkit for the uinput setup: not possible from inside; the policy and the privileged step must come from the host.
   - The sandbox's `/usr` is the runtime's: it has no `/usr/share/polkit-1` and no `pkexec`. The host's `/usr/share/polkit-1/actions` is root-owned and not visible to the app.
   - `--system-talk-name=org.freedesktop.PolicyKit1` lets the app reach the polkit authority (`EnumerateActions` listed the host's actions), but only actions already installed on the host can be checked; a Flatpak cannot install one. A `CheckAuthorization` call with a made-up subject and action was refused ("Only trusted callers ... can use CheckAuthorization() for subjects belonging to other identities"); a correct subject (the app's own bus name) was not exercised, because the runtime has no D-Bus client library besides `gdbus`.
   - `flatpak-spawn --host pkexec` would need the talk-name of point 2, and an action on the host all the same.
   - The udev rule and uinput group are also root-only host files. Flathub: "complicated post installation setups for core functionality" is an impermissible submission, so a Flathub app whose core function needs this setup is expected to be refused.

5. Read the KDE keyboard layouts: works with two permissions.
   - `--talk-name=org.kde.keyboard`: `gdbus call --session --dest org.kde.keyboard --object-path /Layouts --method org.kde.KeyboardLayouts.getLayoutsList` returned the layouts; without it, `ServiceUnknown`. The interface is on the session bus, served by kwin_wayland here.
   - `--filesystem=xdg-config/kxkbrc:ro`: the file read fine; without it the sandbox does not see it. The Settings portal (`ReadAll`) does not expose the layout list or kxkbrc, so there is no portal route.
   - Flathub: a read-only single-file xdg-config permission is the finish-args-arbitrary-xdg-config-mode-access case (needs an explanation); the session-bus talk-name is judged case by case (not verified).

Verdict:
- A Flatpak is viable technically, with finish-args `--share=network`, `--talk-name=org.freedesktop.systemd1`, `--filesystem=xdg-config/systemd:create`, `--talk-name=org.kde.keyboard`, `--filesystem=xdg-config/kxkbrc:ro`, and without `org.freedesktop.Flatpak`: the host unit runs the kanata shipped in the Flatpak's files. The uinput/udev setup (issue 49) cannot be done from the Flatpak and needs a host step in any case.
- A Flathub Flatpak is not viable as the main way to ship: the core function needs a host setup that cannot be reached by polkit from the sandbox, the Flathub policy refuses host-dependent apps, the escape hatch (`org.freedesktop.Flatpak`) is not granted to this kind of app, and the remaining permissions are broad enough to need individual approval.
- Packaging (issue 8): the primary artefact is a native package (RPM first) that also installs the polkit policy and the udev rule. A Flatpak is an optional second artefact from the project's own remote, with the finish-args above and a documented one-time host command for the uinput setup.
- Polkit setup (issue 49): implement it for the native package (a policy and a pkexec-run helper, installed by the package). Inside a Flatpak the app shows the exact commands for the user to run in a terminal instead of calling polkit.

## Consequences
- The app has to detect it runs in a Flatpak (`/.flatpak-info`) and then take the unit's ExecStart from the Flatpak's files path and the setup from a shown command, so packaging splits the code paths for 8 and 49.
- A native package stays the supported route; the Flatpak lags in features (no polkit) but keeps the same unit and TCP logic.
- A unit pointing into the Flatpak's files stops working when the app is uninstalled or moved between user and system installs; the app must rewrite the unit on start.

## Alternatives
- `--talk-name=org.freedesktop.Flatpak` with `flatpak-spawn --host` everywhere: works, simplest code, but full sandbox escape and refused on Flathub in practice.
- Run kanata inside the sandbox with `--device=all`: no host unit path dependency, but the unit becomes `flatpak run ...`, the sandbox is the widest device permission, and it still needs the host udev/group setup.
- Ship only a Flatpak and tell users to do the host setup by hand: fails Flathub's "complicated post installation setups" rule and gives a worse first run than a package.
