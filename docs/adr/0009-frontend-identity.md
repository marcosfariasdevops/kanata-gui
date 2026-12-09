# 0009: Each frontend is its own application; kanata's data is shared

Status: accepted, 2026-12-08. Amends [ADR 0004](0004-config-ownership.md) (the directories of the settings and of the frontend's own state) and [ADR 0006](0006-flatpak-sandbox.md) (the app ids, the background bus name and the directories a Flatpak reaches). Builds on [ADR 0002](0002-stack.md) (the stack is the KDE frontend's) and [ADR 0003](0003-drive-kanata.md) (one user unit). Frontends sit behind one session as [ADR 0008](0008-session-and-frontends.md) says; where settings and state files go is [ADR 0010](0010-settings-and-state.md)'s. #92 asked for it.

## Context
kanata-gui has one frontend today, KDE with Kirigami. A GNOME frontend and a headless one are planned, so several frontends can be installed on one machine.

usbguard-gui shipped alpha.1 as one package with one app id. Its ADR 0024 (frontend boundary and identity) then split them into one id and one package per frontend, and users had to uninstall the old package first and lost their settings. Its ADR 0032 found that a unique `GApplication` took the single instance away from the shared code. This record names things for several frontends before the first release, so nothing has to be renamed later.

One thing differs from usbguard-gui. There, the daemon and its store are shared and each app keeps its own directories. Here, no daemon exists: kanata runs as one user unit ([ADR 0003](0003-drive-kanata.md), [ADR 0007](0007-user-unit-and-foreign-kanata.md)), and the presets, the generated config and the unit belong to the user. They are the same whichever frontend is open, because there is only one unit.

## Decision

### App ids
- A frontend's app id is `dev.marcosfarias.KanataGui.<Frontend>`: `dev.marcosfarias.KanataGui.Kde` now, `dev.marcosfarias.KanataGui.Gnome` later. It names the desktop file, the metainfo, the icon, the Flatpak and the single-instance bus name.
- The bare prefix `dev.marcosfarias.KanataGui` belongs to no frontend. It names what is shared on the bus and in polkit: the setup action `dev.marcosfarias.KanataGui.setup` ([ADR 0014](0014-privileged-setup.md)) and the background bus name below. The shared gettext domain is `kanata-gui` ([ADR 0011](0011-user-facing-text-in-core.md)).
- The headless frontend is a test harness, not a desktop application. It has no app id and no package.

### Binaries and packages
- Binaries are named like their packages: `kanata-gui-kde` now, `kanata-gui-gnome` later.
- `kanata-gui-common` holds what every frontend needs and no frontend owns: the gettext catalog, `kanata-gui-ctl` ([ADR 0012](0012-revert-outlives-the-app.md)), `kanata-gui-setup` and its polkit policy, the udev rule, the sysusers and modules-load entries, and the bundled kanata ([ADR 0014](0014-privileged-setup.md), [ADR 0015](0015-packaging.md)). It holds no frontend code. Each file is owned by this one package, so two frontends install side by side.
- A frontend package depends on `kanata-gui-common` at exactly its own version. The two come from one tag, and the frontend calls the helpers by their command line, which is only stable inside a version.
- There is no package named plain `kanata-gui`, not even as a metapackage: a metapackage would have to pick one frontend. A Flatpak is a release artifact per frontend ([ADR 0015](0015-packaging.md)).
- A build names its package (`cargo build -p kanata-gui-kde`), so a distro build of one frontend does not need the other toolkit's development packages.

### Directories
kanata's data is the user's and the same in every frontend:
- The presets and `settings.toml` live in `$XDG_CONFIG_HOME/kanata-gui/`; `active.kbd`, the shared `state.toml` and the revert record `pending-revert.toml` ([ADR 0012](0012-revert-outlives-the-app.md)) in `$XDG_STATE_HOME/kanata-gui/`, as [ADR 0004](0004-config-ownership.md) fixes for presets and `active.kbd`. The one unit `kanata-gui-kanata.service` stays where [ADR 0007](0007-user-unit-and-foreign-kanata.md) puts it.
- A frontend's own UI state, its window size and position, is its own `state.toml` in `$XDG_STATE_HOME/kanata-gui-kde/` (`kanata-gui-gnome/` for the other). A frontend has no config directory of its own.
- The keys of each file and the TOML formats are [ADR 0010](0010-settings-and-state.md)'s. A setting that changes what kanata runs (the active preset, the port, the binary path) is kanata's data and goes under `kanata-gui/`. This amends [ADR 0004](0004-config-ownership.md), which put every setting in one KConfig file owned by the app.
- The shared code owns the formats of both and is their only reader and writer. A frontend never reads these files itself.

### Single instance
- It belongs to the session, not to the toolkit. The session claims the frontend's app id as a well-known name on the session bus and exports `org.freedesktop.Application`. A second launch calls `Activate` on it, which carries the activation token, and the first instance raises its window.
- Every toolkit application is non-unique and parses no arguments: `QApplication` creates no name; a GNOME frontend would pass `NON_UNIQUE` to its `GApplication`. usbguard-gui's ADR 0032 found why: a unique `GApplication` with the same id tries to own the same name, takes the first run for its primary instance and ends the real one without a window. The program's arguments are the session's.
- Two frontends have two ids, so both may run at once, each its own single instance. They share one kanata and one set of files, so a change one makes is visible to the other the next time it reads, and the writes are atomic ([ADR 0004](0004-config-ownership.md)).
- Without a session bus there is no single instance, and the app runs anyway.

### Tray and notifications
- With two frontends installed, exactly one app per user session shows the tray icon and the notifications. It is the one that owns the bus name `dev.marcosfarias.KanataGui.Background`.
- The request allows queueing and neither replaces an owner nor lets itself be replaced, as usbguard-gui's ADR 0024 does. A frontend started while another app owns the name opens its window only and waits in the queue. When the owner quits, the bus hands the name to the next app in the queue, which starts the background part. A frontend started with `--autostart` that finds a live first instance (the single-instance claim) exits with code 0; with none it carries on and queues.
- The name serves no object and nothing calls it. Its only job is to stop a second tray icon and notifications shown twice.
- A Flatpak needs `--own-name=dev.marcosfarias.KanataGui.Background`, since the name is outside its app id; this adds it to [ADR 0006](0006-flatpak-sandbox.md)'s finish-args ([ADR 0015](0015-packaging.md) lists them). An app may own its own id with no permission.
- The tray, the notifications, autostart and shortcuts are #110, decided by [ADR 0020](0020-tray-and-desktop-seams.md).

## Consequences
- A user can install a second frontend later without touching the first. No rename, no uninstall, no lost presets.
- A preset made in one frontend is there in the other, and one unit runs kanata for both. Neither app has a copy of the state to keep in step.
- A Flatpak has a private `~/.var/app/<app id>`, so it reaches the shared directories only by a filesystem permission. The two it needs are `xdg-config/kanata-gui:create` and, since Flatpak 1.18.6 has no `xdg-state` keyword (checked in `flatpak-metadata(5)`), `~/.local/state/kanata-gui:create`, added to [ADR 0006](0006-flatpak-sandbox.md)'s finish-args ([ADR 0015](0015-packaging.md) lists them). The release Flatpak is not on Flathub ([ADR 0015](0015-packaging.md)), so no Flathub review has to accept them. A Flatpak that ran without them would keep a private copy and diverge from a native install. The frontend's own `kanata-gui-kde/` stays in the sandbox's private directory.
- The unit's `ExecStart` names one kanata binary. Two frontends in different packaging forms (a native package and a Flatpak) can name different ones, and the unit follows whichever app wrote it last. [ADR 0006](0006-flatpak-sandbox.md) already has the app rewrite the unit on start; the binaries are the same version when both come from one tag.
- The background name can be taken first by any process of the user's session, and then no app shows a tray icon. Such a process could already end the app or edit its files, and it gains nothing over kanata.
- Settings that are the frontend's own, such as the window, are per app: a user running both sets them in each.
- #97 applies the ids, binary names and directories to the scaffold.

## Alternatives considered
- One app id for all frontends: two apps would fight over one desktop file, one Flatpak id and one single-instance name.
- Per-frontend directories for everything, as usbguard-gui does: its presets are shared through the root store, so nothing was lost there. Here the presets would live twice, and a user who adds a frontend would find an empty app and two sets to keep in step.
- One package `kanata-gui` with every frontend inside: it would need both toolkits installed, and a distro could not ship one without the other.
- A `kanata-gui` metapackage that pulls in a frontend: it would have to choose one, and nothing upgrades from it.
- The background part chosen by a setting or by the desktop: a rule to keep right on every desktop, where the bus queue already gives one owner and a take-over.
- Replacing the owner of the background name, the newest app wins: the tray icon would jump between apps as windows open.
- A unique `GApplication` or `KDBusService` for the single instance: a second implementation of activation that conflicts with the session's, as usbguard-gui's ADR 0032 found.
