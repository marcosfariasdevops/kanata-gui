# 0009: The unit's settings, its lifecycle, and other kanatas

Status: accepted, 2026-12-01.

## Context
[ADR 0003](0003-drive-kanata.md) fixes that the app runs kanata as the user unit `kanata-gui-kanata.service` through the `systemctl --user` and `journalctl --user` CLIs, with `Type=notify`, `--no-wait` and `Restart=on-failure`. It leaves open the exact unit text, what happens on each action, and what to do about a kanata that is not ours. The code is `crates/core/src/service` and `crates/core/src/conflict.rs`.

## Decision

### The unit
- Written to `<config dir>/systemd/user/kanata-gui-kanata.service` (the caller resolves the directory), atomically ([ADR 0004](0004-config-ownership.md)), followed by `daemon-reload`. A file that already has the right text is not rewritten.
- `ExecStart` is the binary's absolute path, `--cfg <active.kbd> --port 127.0.0.1:<port> --no-wait`, no shell. Words are quoted per systemd.syntax (`%` and `$` doubled).
- `Restart=on-failure`, `RestartSec=2`, `StartLimitIntervalSec=60`, `StartLimitBurst=5`: a config that crashes kanata ends in `failed` after five tries (about 20 s with kanata's two second startup) instead of looping. `WantedBy=default.target` for enable at login.
- Starting a unit in `failed` state first runs `reset-failed`: after the start limit systemd refuses to start the unit until it is cleared.

### State shown to the user
`ActiveState`, `SubState` and `Result` map to: not installed (`LoadState=not-found`), starting (`activating`, including the wait before a restart), running, stopped (`inactive`, which includes the emergency exit: SIGTERM is a clean stop, so `Result=success`), and failed with a reason and whether the start limit was hit.

### Actions
- A port or binary change rewrites the unit and reloads; a running or starting unit is then restarted, a stopped one is left stopped (changing a setting must not start a remapper the user stopped). Start and restart write the unit first, so they never run an out-of-date file.
- When the user is in the uinput group per `/etc/group` but the session's groups (`/proc/self/status`) lack it, start and restart do nothing and report "log out and back in". When the user is not in the group at all, the unit is started and kanata's own error shows (the setup is #14's job).
- The pre-start port probe of ADR 0003 belongs to the TCP client (#11), not to this module.

### Another kanata
The app looks for it before starting ours and shows the result (#15). It looks at user units, system units and processes:
- A service unit counts when it is active, activating or enabled, and its name contains `kanata` (not `kanata-gui...`) or its `ExecStart` binary, or the first word of its command line, is `kanata` or `kanata_*`. Arguments are not matched: a path such as `~/kanata/x.kbd` is not a kanata.
- A process counts when `/proc/<pid>/comm` or the name of its `exe` is such a binary. Our unit's main process and the main process of an already found unit are not reported again.
- What the app does: a **user unit** gets stop and disable (the app owns the user's systemd instance). A **system unit** gets an explanation and `sudo systemctl disable --now <unit>` (`stop` when it is not enabled). A **process** of the user gets `kill <pid>`; one of root or another user gets `sudo kill <pid>`. The app never runs as root and does not end processes itself.
- A place that cannot be searched (no bus, unreadable `/proc`) is reported as skipped, not as clean.

## Consequences
- A start-limit failure is visible and recoverable by pressing start again.
- A kanata run by a wrapper script (`sh -c`) under a unit with an unrelated name is not found by ExecStart; a bare process of it is still found by name.
- The detection reads systemd and `/proc` through two seams, so tests need no running systemd.

## Alternatives
- Restart a stopped unit when the port changes: surprising, it would start remapping unasked.
- Block start when another kanata is found: the user may know better; the app reports and offers the action.
- End the user's own foreign process from the app (SIGTERM): needs a signal API for little gain over showing the command.
