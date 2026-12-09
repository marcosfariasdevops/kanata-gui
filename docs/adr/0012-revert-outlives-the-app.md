# 0012: The revert countdown is a systemd timer that outlives the app

Status: accepted, 2026-12-08. Amends [ADR 0003](0003-drive-kanata.md) (its "Reload or restart" section: the countdown runs in a transient user timer, not in the app, and that timer is made over D-Bus) and [ADR 0004](0004-config-ownership.md) (the state directory holds the revert record). Builds on [ADR 0006](0006-flatpak-sandbox.md) (what a Flatpak reaches), [ADR 0007](0007-user-unit-and-foreign-kanata.md) (the unit and its states), [ADR 0008](0008-session-and-frontends.md) (the session shows the countdown), [ADR 0009](0009-frontend-identity.md) (`kanata-gui-ctl` in `kanata-gui-common`, the shared state directory) and [ADR 0010](0010-settings-and-state.md) (versioned TOML). Changes #21. #95 asked for it. Amended by [ADR 0025](0025-keep-from-any-session.md): the record also carries the preset on trial, which Keep saves in any session. Amended by [ADR 0029](0029-a-preset-per-keyboard.md): the record (version 2) names its kanata instance and restores that instance's drop-in.

## Context
An apply can leave the keyboard unusable: a layer with no way out, a key that no longer types. [ADR 0003](0003-drive-kanata.md) answers with a revert countdown, but runs it in the app. Closing the window, quitting, a crash or a frontend that is killed then leaves the new config live with nobody to revert it, which is the case the countdown exists for.

usbguard-gui met the same risk. Its ADR 0010 (Paused is a hold the app keeps and ends) kept the hold in the app, so a killed app left the system loosened until the app next started. Its ADR 0025 (the Helper keeps the Paused hold and ends Paused at its deadline) moved the hold out a day later: a transient systemd timer, made with `StartTransientUnit`, runs a small program that ends it. kanata-gui has no root daemon: kanata is a user unit ([ADR 0007](0007-user-unit-and-foreign-kanata.md)), so the timer lives in the user's own systemd manager and needs no privilege.

## Decision

### The apply
#21 is the pipeline; this record is what makes its revert independent of the app.
1. After `kanata --check` passes on the candidate, the apply writes the **revert record** and only then renames the candidate over active.kbd. The record holds everything a revert needs, so the program that reverts reads nothing else (below).
2. It then schedules the **revert timer**, which runs `kanata-gui-ctl revert` after N seconds, and only then reloads, restarts or starts kanata ([ADR 0003](0003-drive-kanata.md)). When the timer cannot be made, the apply restores the previous text, removes the record and stops with an error; kanata is not touched.
3. **Keep** stops the timer and removes the record. **Revert** runs `kanata-gui-ctl revert` at once. Both are session commands ([ADR 0008](0008-session-and-frontends.md)), so every frontend and the headless one do the same.
4. A failed reload, a timed-out `ReloadResult`, a unit that fails to start, or kanata dying after the reload reverts at once, as [ADR 0003](0003-drive-kanata.md) and #21 say.
5. A new apply is refused while a record is pending: the user answers Keep or Revert first. The record therefore always holds the last kept config, never an unconfirmed one.

### The record
- The file `pending-revert.toml` in the shared state directory, next to active.kbd (`$XDG_STATE_HOME/kanata-gui/`, [ADR 0004](0004-config-ownership.md), [ADR 0009](0009-frontend-identity.md)). It is not a key of `state.toml` ([ADR 0010](0010-settings-and-state.md)): it has its own writer and lifetime.
- TOML with a top-level `version` ([ADR 0010](0010-settings-and-state.md)), written atomically with mode 0600 ([ADR 0004](0004-config-ownership.md)): it holds config text.
- Its keys: the previous text of active.kbd, or a mark that there was none; the absolute path of active.kbd; the previous unit text and the unit file's absolute path, when the apply changed the unit (the port, the binary); the previous active preset's name; whether the unit was active before the apply; the class of the change (reload or restart); and the port kanata listened on before the apply.
- One lock serialises Keep and a revert: `kanata-gui-ctl` takes an exclusive `flock` on `pending-revert.lock` in the same directory for the whole revert. Keep takes it without waiting; when it is held, a revert is already running and Keep reports that instead of keeping.

### kanata-gui-ctl
- A small binary with no toolkit, built on `crates/core` alone (source in crates/ctl, written in #107), shipped in `kanata-gui-common` ([ADR 0009](0009-frontend-identity.md)) at /usr/libexec/kanata-gui/kanata-gui-ctl beside the bundled kanata ([ADR 0015](0015-packaging.md)).
- `kanata-gui-ctl revert --state-dir <dir>`: the directory comes as an absolute argument, so the program reads no environment. The user manager's environment is not the session's, and in a Flatpak the program runs on the host, outside the sandbox.
- It is idempotent: with no record it does nothing and exits 0. With one, under the lock, it:
  1. stops the timer, when it still waits (a Revert pressed before it fired);
  2. writes the previous text over active.kbd atomically, or removes active.kbd when there was none, and writes the previous unit text back and reloads the manager (daemon-reload) when the record has one;
  3. puts the previous active preset back in `state.toml`;
  4. brings kanata back: a unit that was not active before the apply is stopped; otherwise a unit that is not active now (the emergency exit, a stop by the user) stays stopped; otherwise it restarts for a restart-class change or a restored unit, and sends `Reload` for a reload-class change, restarting when the reload fails ([ADR 0003](0003-drive-kanata.md));
  5. removes the record, then exits 0. A failed step leaves the record, and exits non-zero with the reason on stderr, which reaches the journal.
- It drives systemd through core's seam, the same one the session uses ([ADR 0013](0013-desktop-integrations.md)), and kanata's TCP port through core's client.

### The timer
- It is made with `StartTransientUnit` on the user manager, `org.freedesktop.systemd1` on the session bus, through core's typed systemd proxy. That one call serves the native packages and the Flatpak; nothing runs `systemd-run`.
- One call makes two units: `kanata-gui-revert.timer`, with the service `kanata-gui-revert.service` as its auxiliary unit (the call's last argument, which is how `systemd-run --on-active` does it).
- The timer: `TimersMonotonic` with `OnActiveSec` of the length, `AccuracyUSec` of one second, `RemainAfterElapse=false`. The default accuracy of one minute would let systemd fire up to a minute late; without `RemainAfterElapse=false` an elapsed timer stays loaded and blocks the next one of the same name.
- The service: `Type=oneshot`, `ExecStart` the absolute path of `kanata-gui-ctl` with `revert --state-dir <dir>`, `CollectMode=inactive-or-failed`, so a failed run does not keep the name taken. It is not retried by systemd; a record left behind is the sign (below).
- The length: N seconds for a reload-class change. A restart-class change adds three seconds, kanata's two second start delay and its half-second release phase rounded up ([ADR 0003](0003-drive-kanata.md)), because the timer is made before the restart and the remap goes live only after it.
- Keep is `StopUnit` on the timer. Stopping it before it fires unloads both units.

### The countdown shown
- The session reads the timer's `NextElapseUSecMonotonic` (interface `org.freedesktop.systemd1.Timer`) once when it makes or finds the timer, and counts against `CLOCK_MONOTONIC`. Both are the same kernel clock, in the sandbox too, so the app and the timer cannot disagree. The session's tick only refreshes the time left ([ADR 0008](0008-session-and-frontends.md)); it never reverts.
- Both pause in a suspend, so the user gets the time that was left after resume.
- A session that starts while the timer waits shows the same countdown, from the same property. Closing the window or quitting changes nothing: the timer fires anyway.

### A record without a timer
A session that starts, or a running session that sees the timer go, looks for a record. A record with neither `kanata-gui-revert.timer` waiting nor `kanata-gui-revert.service` running is reverted at once, by running `kanata-gui-ctl revert` (#21, step 6), and the user is told. This covers every way the timer can be lost: logout, reboot, a crash of the user manager, and a `kanata-gui-ctl` that failed or was not found.

### Edge cases
- **Logout during the countdown.** Without lingering, the user manager stops when the last session ends: kanata's unit stops and the transient timer is gone. At the next login, an enabled unit starts kanata on the unconfirmed active.kbd; the first session that starts reverts it, as above. Until then the emergency exit works ([ADR 0003](0003-drive-kanata.md)). With lingering on, the manager stays and the timer fires as usual.
- **A restart-class change.** The timer is made before the restart with the added time, so a crash of the app during the restart still reverts. A unit that fails to start reverts at once ([ADR 0007](0007-user-unit-and-foreign-kanata.md)); a unit that changed (port, binary) is restored with its previous text by the revert.
- **A kanata-gui-ctl that moved.** The path is resolved at each apply and written into the transient service, so it is never older than the countdown. In a Flatpak it is a path into the Flatpak's files through `current/active` (`<installation>/app/<app id>/current/active/files/...`), the same form [ADR 0006](0006-flatpak-sandbox.md) uses for kanata: an update during the countdown moves `active` to the new deployment, and the path still resolves. An uninstall, or a move between a user and a system installation, during the countdown makes the service fail with status 203/EXEC; the record stays, and the next session reverts it.
- **Two frontends.** The record and the timer are kanata's data, not a frontend's ([ADR 0009](0009-frontend-identity.md)): each session sees the same countdown, and either may answer it.

### Spike: systemd-run or StartTransientUnit
Measured on the development machine (systemd 262, Fedora 45, user manager, `busctl --user`):
- `StartTransientUnit` with `TimersMonotonic` `[("OnActiveSec", 3000000)]`, `AccuracyUSec=1000000`, `RemainAfterElapse=false` and an auxiliary oneshot service fired the service after 3.3 seconds. With the default accuracy, a timer of one second had not fired after 2.5 seconds.
- `NextElapseUSecMonotonic` read just after the call was the creation time plus the length, measured against `CLOCK_MONOTONIC` in the same instant.
- After the elapse, with `RemainAfterElapse=false`, the timer was unloaded (`LoadState=not-found`). With the default it stayed `active` and `elapsed`, and a second `StartTransientUnit` of the same name failed with "already loaded".
- `StopUnit` on a waiting timer unloaded the timer and its service.
- A service whose `ExecStart` did not exist failed with 203/EXEC and stayed loaded as `failed` until `reset-failed`; `CollectMode=inactive-or-failed` is what `systemd-run --collect` sets to avoid that.

A Flatpak has no `systemd-run` and no `systemctl` ([ADR 0006](0006-flatpak-sandbox.md)), but `--talk-name=org.freedesktop.systemd1` gives it the user manager's whole `Manager` interface: ADR 0006 measured `StartUnit`, `Reload` and `EnableUnitFiles` through it, and the talk-name filters by name, not by method. So D-Bus is one path for both, and `systemd-run` would be a second path for the native packages only. Not measured: `StartTransientUnit` from inside a Flatpak; #107's Flatpak smoke test runs it.

## Consequences
- Quitting, closing or killing a frontend during the countdown cannot leave an unconfirmed config: the user manager reverts it. The headless scenario (#99) proves it by quitting during the countdown.
- The countdown depends on the user's systemd manager over D-Bus. The app needs that manager anyway ([ADR 0003](0003-drive-kanata.md)), and [ADR 0013](0013-desktop-integrations.md) drives the whole systemd seam over the same typed proxies, so the timer adds calls, not a client; [ADR 0003](0003-drive-kanata.md)'s "it does not use D-Bus" no longer holds.
- After a logout without lingering, an enabled unit runs the unconfirmed config from the next login until a frontend starts. Starting a frontend at login (#110) narrows that window.
- A revert by `kanata-gui-ctl` sends a `Reload` the session did not send, so a running session sees an unexpected `ConfigFileReload` and its next apply restarts instead of reloading ([ADR 0003](0003-drive-kanata.md)). That costs time, not correctness.
- An apply waits for Keep or Revert before the next one.
- `kanata-gui-ctl`'s command line is an interface between the frontend and `kanata-gui-common`, stable within one version ([ADR 0009](0009-frontend-identity.md)).
- #107 writes `kanata-gui-ctl`, the record and the timer; #21 writes the pipeline, the session's part and the countdown on top of them.

## Alternatives considered
- **The countdown in the app** ([ADR 0003](0003-drive-kanata.md) as it was): it dies with the app, which is usbguard-gui's ADR 0010 mistake.
- **`systemd-run --user`**: the same call underneath, but not in a Flatpak, so the code would split between native and Flatpak; and it parses a command line where the D-Bus call takes typed properties.
- **A calendar timer (`OnCalendar=`) instead of a monotonic one**: it would fire at resume when the deadline passed in a suspend, reverting before the user could see the result. A countdown of seconds is about time the user had, so it pauses with the machine.
- **`ExecStartPre=` in kanata's unit to revert an orphaned record before kanata starts at login**: closes the logout window, but makes every start of kanata depend on `kanata-gui-ctl`'s path, which a Flatpak moves, and the revert's own restart would run it again while the revert holds the lock.
- **systemd retrying a failed revert (`Restart=on-failure`)**: a missing binary would retry forever; the record left behind already makes the next session revert, and a running session shows it.
- **A second apply during the countdown that keeps the first record**: possible, but two pending changes and one countdown are harder to explain than "keep or revert first".
