# 0007: The unit's settings, its lifecycle, and other kanatas

Status: accepted, 2026-12-01; amended by [ADR 0013](0013-desktop-integrations.md): the unit's properties and the search for another kanata are read over `org.freedesktop.systemd1`, not from `systemctl show`. Partly superseded by [ADR 0029](0029-a-preset-per-keyboard.md): the unit is a template with an instance per keyboard, its port in a drop-in, and our units are found by the template's prefix.

## Context
[ADR 0003](0003-drive-kanata.md) fixes that the app runs kanata as the user unit `kanata-gui-kanata.service` through the `systemctl --user` and `journalctl --user` CLIs, with `Type=notify`, `--no-wait` and `Restart=on-failure`. It leaves open the exact unit text, what happens on each action, and what to do about a kanata that is not ours. The code is `crates/core/src/service` and `crates/core/src/conflict.rs`.

## Decision

### The unit
- Written to `<config dir>/systemd/user/kanata-gui-kanata.service` (the caller resolves the directory), atomically ([ADR 0004](0004-config-ownership.md)): a unique temp file (pid and counter) in the same directory, fsynced, renamed, then the directory fsynced. Mode 0644: the file holds no secret and systemd reads it as the user.
- `ExecStart` is the binary's absolute path, `--cfg <active.kbd> --port 127.0.0.1:<port> --no-wait`, no shell. Words are quoted per systemd.syntax (`%` and `$` doubled).
- `Restart=on-failure`, `RestartSec=2`, `StartLimitIntervalSec=60`, `StartLimitBurst=5`: a config that crashes kanata ends in `failed` after five tries instead of looping. When kanata exits at once, as on a config that does not parse, that is five starts with four `RestartSec` waits between them, about 8 to 10 seconds; when kanata runs its two second startup delay before failing, each try takes that much longer. `WantedBy=default.target` for enable at login.
- Starting a unit in `failed` state first runs `reset-failed`: after the start limit systemd refuses to start the unit until it is cleared.
- The generated text is checked by `systemd-analyze verify` in a test when the tool is installed; the dev box does not have it, so the test prints a note and passes there.

### When the unit is reloaded and restarted
- The decision to run `daemon-reload` comes from systemd, not from whether the app wrote the file: the app reads `NeedDaemonReload` (and `LoadState=not-found` for a unit that was never loaded) from `systemctl show`. A reload that failed after the write therefore leaves `NeedDaemonReload=yes`, and the next apply or start retries it.
- When a reload happened and kanata is running or starting, it is restarted, because the old process still has the old port or binary; a stopped unit is only reloaded (changing a setting must not start a remapper the user stopped). The loaded `ExecStart` is not compared with the wanted one: after a reload systemd shows the new definition while the old process still runs, so it cannot tell a stale process.
- `start` on a running unit whose reload was pending is a restart for the same reason.
- Start and restart write the unit first, so they never run an out-of-date file.

### State shown to the user
`LoadState`, `ActiveState` and `Result` map to: not installed (`not-found`), broken (`bad-setting`, `error`, `masked`, with the load state), starting (`activating`, including the wait in `auto-restart` before a retry), running, stopping (`deactivating`), stopped (`inactive`, which includes the emergency exit: SIGTERM is a clean stop, so `Result=success`), and failed with a reason and whether the start limit was hit.

A failed start job is not the final state: with `Restart=on-failure` the unit waits in `auto-restart` and reaches `failed` with `start-limit-hit` only after more tries. `StartFailed` carries the state at that moment and the last journal lines; the caller polls the status afterwards.

"Starts at login" means `UnitFileState` `enabled` or `enabled-runtime` (enabled until the next boot). `linked` and `linked-runtime` do not count: a link makes a unit file visible but adds it to no target.

### uinput
When the user is in the group that owns /dev/uinput per `/etc/group` but the session's groups (`/proc/self/status`) lack it, start and restart do nothing and report "log out and back in". When the user is not in the group at all, the unit is started and kanata's own error shows (the setup is #14's job). Only `/etc/group` is read: a group that comes from NSS alone (sssd, LDAP) is not seen. The pre-start port probe of ADR 0003 belongs to the TCP client (#11), not to this module.

### Another kanata
The app looks for it before starting ours and shows the result (#15). It looks at user units, system units and processes:
- Service units that are active, activating or enabled are the candidates, taken from one `list-units` and one `list-unit-files` per scope, and read with a single `systemctl show` for all of them (no process per unit). A candidate counts when the `path=` of its `ExecStart` is a kanata binary. `argv[]=` is not used: it is the arguments joined by spaces, so a word containing a space cannot be told from two, while `path=` runs to the next ` ;`. A unit with kanata in its name (not `kanata-gui...`) whose `ExecStart` cannot be read is reported as possible, with an explanation and no action; a name never counts when the binary is known not to be kanata.
- A kanata binary is named `kanata`, `kanata_cmd_allowed` or `kanata_linux_*` (the names of upstream's Linux release artifacts, from its workflow `linux-build.yml` in the reference submodule); not any other `kanata_*`, and never `kanata-gui` or `kanata_gui`.
- A process counts when `/proc/<pid>/comm` or the name of its `exe` is such a binary. Never reported: a zombie (`State: Z`), a pid the caller passes as its own (our unit's main pid, plus helpers such as a running `kanata --check`), a process whose `/proc/<pid>/cgroup` names our unit (this keeps our kanata out of the list when systemd cannot be asked for the main pid), and the main process of a unit already found (it is reported once, as the unit).
- What the app does: a **user unit** that runs kanata gets stop and disable (the app owns the user's systemd instance). A **system unit** gets an explanation and `sudo systemctl disable --now <unit>` (`stop` when it is not enabled). A **process** of the user gets `kill <pid>`; one of root or another user gets `sudo kill <pid>`. The app never runs as root and does not end processes itself.
- A place that cannot be searched (no bus, unreadable `/proc`) is reported as skipped, not as clean.

## Consequences
- A start-limit failure is visible and recoverable by pressing start again.
- A kanata started through a wrapper (`sh -c`) under a unit with an unrelated name is not found by ExecStart; a bare process of it is still found by name.
- The detection reads systemd and `/proc` through two seams, so tests need no running systemd.

## Alternatives
- Restart a stopped unit when the port changes: surprising, it would start remapping unasked.
- Decide on a reload by comparing the file with the new text: a failed reload would not be retried.
- Block start when another kanata is found: the user may know better; the app reports and offers the action.
- End the user's own foreign process from the app (SIGTERM): needs a signal API for little gain over showing the command.
