# 0010: Settings and state are versioned TOML files that only the shared crates touch

Status: accepted, 2026-12-08. Supersedes the Settings section of [ADR 0004](0004-config-ownership.md) (KConfig in the app crate). Builds on [ADR 0002](0002-stack.md) (core has no Qt), [ADR 0008](0008-session-and-frontends.md) (one session, thin frontends) and [ADR 0009](0009-frontend-identity.md) (which directory is shared). #93 asked for it. Amended by [ADR 0029](0029-a-preset-per-keyboard.md): `settings.toml` (version 2) holds the claimed keyboards with their ports, and `state.toml` the preset each instance last ran.

## Context
[ADR 0004](0004-config-ownership.md) put the settings in KConfig (`kanata-guirc`), owned by the app crate. KConfig is KDE's. A GNOME frontend, or the headless one, would have to read the same values another way or keep its own copy, and the TCP port and the kanata binary are not a frontend's business: they end up in the one unit ([ADR 0007](0007-user-unit-and-foreign-kanata.md)) that every frontend shares.

usbguard-gui made the same mistake with ki18n and had to move it out when a second frontend came (its ADR 0006, replaced by its ADR 0026). Its answer for settings was already the one here: its ADR 0009 kept two versioned TOML files read and written by its core, and its ADR 0024 only had to make the directories per frontend. This record takes that design, and fixes the directories for several frontends from the start ([ADR 0009](0009-frontend-identity.md)). Unlike usbguard-gui, kanata-gui has no root daemon: everything here is the user's own file, in the user's own directories.

## Decision

### Two files
- `settings.toml` holds what the user chooses: the kanata TCP port, the kanata binary path, the physical keyboard layout, whether the keyboard view follows kanata's active layer, and the tray options.
- `state.toml` holds what the app remembers: the active preset name, the kept presets, in a Flatpak the Background portal's last answer on starting at login ([ADR 0020](0020-tray-and-desktop-seams.md)), and the window state.
- Settings are things a user can reasonably edit by hand, back up or copy to another machine. State changes without the user asking (a window moved, a preset activated) and is not worth backing up. Splitting them follows the XDG split between config and state, as [ADR 0004](0004-config-ownership.md) does for presets and `active.kbd`.
- Every key has a default. A file that is missing, or a key that is missing, takes the default. The first run writes nothing it does not need to.

### Where each file lives
[ADR 0009](0009-frontend-identity.md) decides that kanata's data is the user's and the same in every frontend, and that only a frontend's own UI state is per frontend. That cuts the two files as follows:

| File | Directory | Holds |
|---|---|---|
| `settings.toml` | `$XDG_CONFIG_HOME/kanata-gui/` | port, kanata binary, layout, follow the active layer, tray options |
| `state.toml` | `$XDG_STATE_HOME/kanata-gui/` | active preset, kept presets, the portal's last autostart answer (Flatpak) |
| `state.toml` | `$XDG_STATE_HOME/kanata-gui-kde/` | that frontend's window state |

- The port, the binary and the layout go into the one unit and the one `active.kbd`, so they are shared. The active preset is shared for the same reason: there is one `active.kbd`.
- The tray options are shared: with two frontends installed exactly one app per session runs the tray ([ADR 0009](0009-frontend-identity.md)), so the option cannot belong to a frontend that may not be the one that runs it.
- The window state is the only per-frontend content. A frontend's directory is named for its binary (`kanata-gui-kde`, later `kanata-gui-gnome`). Both files use the same format and the same code; only the directory differs.
- Both variables are honoured with the specification's defaults (`~/.config`, `~/.local/state`), resolved once by the caller and handed to core as values, as in [ADR 0004](0004-config-ownership.md). In the Flatpak the variables point into the sandbox's private directory: the frontend's own directory stays there, and the shared `kanata-gui/` directories are the host's `~/.config/kanata-gui` and `~/.local/state/kanata-gui`, reached through [ADR 0009](0009-frontend-identity.md)'s filesystem permissions.
- Directories are created 0700 and files 0600 ([ADR 0004](0004-config-ownership.md)): the active preset's name is not secret, but the same helpers write everything.

### The format
- TOML, read and written with serde. Each file has a top-level integer `version`, 1 now.
- Unknown keys are ignored when reading, so an older file with removed keys, or a file edited by hand, still loads. They are not preserved on write: the app writes the keys it knows.
- Every write is atomic ([ADR 0004](0004-config-ownership.md)): a temp file in the same directory, flushed, renamed over the target, using the same helper as presets and `active.kbd`. A failed write leaves the old file.
- A file is written only when a value changed, never at start.

### A file the app cannot trust
- A file that cannot be read, is not valid TOML, has no `version` or an invalid one, or has a version newer than this app knows, or holds a value of the wrong type or out of range (an unknown layout, port 0), is reported and left untouched.
- The app then runs on the defaults, in memory. A change the user makes lasts until the app quits; nothing is written to that file until the user fixes or removes it. The report names the file and the reason, and reaches the frontend as an event.
- This is the rule the preset schema uses ([ADR 0004](0004-config-ownership.md)): an older app never damages a file a newer one wrote, and going back to an older version keeps the newer settings intact. One difference: a preset can be offered read-only, while a settings file has no read-only view, so the defaults stand in.

### Migrations
A file whose version is older than the current one is migrated on load, step by step, N to N+1. Each step is a pure function over the parsed value, in core, with a test over a fixture of that version. The migrated value lives in memory and the file is rewritten at the next save; the first migrating save keeps the old file as `<name>.toml.bak`, as for presets. A change a reader of the previous version cannot read bumps `version` and adds a migration in the same change.

### Who touches the files
- Only core and the session ([ADR 0008](0008-session-and-frontends.md)) read or write them. A frontend gets the values in events and changes them through commands. It never opens a file, and it links no settings library of its own (no KConfig, no QSettings, no GSettings).
- The check that keeps frontends off the files is the boundary check of [ADR 0008](0008-session-and-frontends.md), not a convention.
- Core takes the two base directories as values; it never reads the environment ([ADR 0004](0004-config-ownership.md)).

### What is not here
- Presets, `active.kbd` and the unit stay as [ADR 0004](0004-config-ownership.md) and [ADR 0007](0007-user-unit-and-foreign-kanata.md) say: they are kanata's data, not settings.
- The revert record ([ADR 0012](0012-revert-outlives-the-app.md)) is state that outlives the app; it has its own record and file, not a key in `state.toml`.
- Which text the user sees is [ADR 0011](0011-user-facing-text-in-core.md).

## Consequences
- Every frontend, including the headless one, reads the same settings; changing the port in one shows in the others.
- Settings are plain text a user can read, back up or delete. A damaged file never costs the user their other settings without telling them.
- A newer file blocks saving rather than being downgraded.
- Core gains a TOML dependency, and no Qt crate gains a settings role: the bridge has less to do and core still builds without Qt.
- A migration is code that stays until a record retires the version.
- `active preset` and `window` do not share a file, so reading one never needs a lock on the other; a window move writes only its frontend's file.
- A user who already ran the first app with KConfig has no settings file to migrate: no release had shipped it.

## Alternatives considered
- KConfig (ADR 0004's choice): ties settings to KDE and to the KDE frontend's process, the ki18n mistake of usbguard-gui again.
- QSettings or GSettings per frontend: each frontend would own its own copy of values that all of them must agree on.
- One file for settings and state: state changes often and is not something to back up or sync; the split follows XDG.
- A JSON file: the issue chose TOML; a user edits settings by hand, and TOML allows comments.
- Overwriting an unreadable or newer file with defaults: loses the user's values without a word.
- Window state in the shared `state.toml`: two frontends would fight over one window geometry.
- Preserving unknown keys on write: needs a format-preserving editor for little gain, since a newer file is never rewritten at all.
