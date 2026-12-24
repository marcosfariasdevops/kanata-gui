# 0004: The app owns the configs it writes; imported .kbd files are text presets

Status: accepted, 2026-12-01; its Settings section is superseded by [ADR 0010](0010-settings-and-state.md): settings and state are versioned TOML files that only the shared crates touch, not KConfig; amended by [ADR 0009](0009-frontend-identity.md): kanata's data is shared under `kanata-gui/` by every frontend, and only a frontend's window state is its own, under `kanata-gui-kde/`; amended by [ADR 0012](0012-revert-outlives-the-app.md): the state directory also holds the revert record. Partly superseded by [ADR 0030](0030-convert-text-presets-with-kanata-parser.md): a text preset may be converted to an app preset, read only through upstream's `kanata-parser`. Amended by [ADR 0029](0029-a-preset-per-keyboard.md): each kanata instance has its own generated config, `active@<instance>.kbd`.

## Context
kanata has no command that dumps a config, and the app never reimplements kanata's config language ([AGENTS.md](../../AGENTS.md)). The app can therefore only show, per key, what it generated itself. It also has to say where each file lives, who writes it, and how it survives a crash while kanata reads it ([ADR 0003](0003-drive-kanata.md)).

## Decision

### Two kinds of preset
- **App preset.** A JSON model is the source of truth. The app generates the .kbd text from it; it never parses a .kbd back into the model. A change to that rule, such as reading a .kbd to fill the model (#47), needs a superseding record.
- **Text preset.** A hand-written .kbd the user imports. It is stored as text, edited as text, validated with `kanata --check` on its file path ([ADR 0003](0003-drive-kanata.md)), and not shown key by key. The app does not rewrite its content. Import copies the file; it does not link to the original.
- A preset's name is its file stem. The extension tells the kinds apart: .json for an app preset, .kbd for a text preset. Two presets cannot share a name across kinds; the app refuses the second.

### Paths
- Presets: `$XDG_CONFIG_HOME/kanata-gui/presets/`.
- The generated config kanata runs: `$XDG_STATE_HOME/kanata-gui/active.kbd`. It is state, derived from the active preset, and the app overwrites it on every apply. Nobody edits it.
- Both honour the XDG variables; when one is unset the app uses the specification's default (`~/.config`, `~/.local/state`). `core` takes the two base directories as values, and the app resolves them once.
- The app creates its directories with mode 0700 and the files with 0600: a config can hold text the user does not want other users to read, and kanata's TCP server can return a layer's text ([ADR 0003](0003-drive-kanata.md)).
- A text preset is copied to active.kbd on apply, and the apply runs `kanata --check` on that candidate active.kbd after the copy ([ADR 0003](0003-drive-kanata.md)), because `include` resolves relative to the file kanata reads. `include` lines in a text preset resolve relative to the file kanata reads, which is active.kbd, not the preset. The app does not rewrite them and does not copy included files; the user keeps such files where the paths point, or avoids `include`.

### Preset JSON schema version
- The top-level key `schema` holds an integer, starting at 1. A file without it, or with a non-integer, is invalid.
- A known older version is migrated step by step on load, N to N+1, each step a pure function in `core` with a test over a fixture of that version. The migrated model lives in memory; the file on disk is rewritten at the next save, and the first migrating save keeps the old file as `<name>.json.bak`.
- An unknown or newer version is refused: the app says so, offers the preset read-only and never writes it, so an older app cannot damage a file a newer one wrote.
- Changing the model in a way an older reader cannot read bumps `schema` and adds a migration in the same change.

### Atomic writes
Every file the app writes (a preset, active.kbd, the unit file, a backup) is written to a temp file in the same directory, flushed (fsync), and renamed over the target. kanata reads active.kbd on a reload and on start, so it must never see a half-written file; rename within a directory is atomic on the file systems this runs on. A failed write leaves the old file and removes the temp file. The temp file's name starts with a dot and ends in .tmp so a directory listing of presets ignores it, and the app removes stale ones at start.

### Settings
Settings are in KConfig, file kanata-guirc, and are owned by crates/app (#57), not by `crates/core`. They hold what is not part of a preset: the active preset name, the TCP port, the kanata binary path and window state. `core` takes them as plain values in its function arguments and never reads KConfig, so it builds and tests without Qt ([ADR 0002](0002-stack.md)).

## Consequences
- Import is lossless: a text preset round-trips byte for byte.
- The per-key editor exists only for app presets; a user with a large hand-written config keeps it as text and loses the visual editor for it.
- A migration is code that must stay forever, or until a record retires an old version.
- Restart versus reload ([ADR 0003](0003-drive-kanata.md)) depends on this split: the app can compare the device options of two app presets, and cannot for a text preset.

## Alternatives
- Parse the .kbd into the model: needs a second implementation of kanata's grammar that drifts with every release.
- Keep the generated .kbd as the only file and edit it in place: the visual editor then has nothing to read its state from.
- Presets as .kbd with a JSON sidecar: two files to keep in step and to write atomically.
- Settings in a JSON file of ours: KDE users and tools expect KConfig, and the bridge already links Qt.
- Linking an imported .kbd instead of copying it: the app would then run a file it does not control, and a move or edit outside the app would change the active config silently.
