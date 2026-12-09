# 0003: Drive kanata through its CLI, a user unit and its TCP port

Status: accepted, 2026-12-01; amended by [ADR 0008](0008-session-and-frontends.md): the threads that drive kanata belong to the session; amended by [ADR 0012](0012-revert-outlives-the-app.md): the revert countdown runs in a transient user timer and `kanata-gui-ctl` reverts, so it outlives the app; amended by [ADR 0013](0013-desktop-integrations.md): the user unit is driven over `org.freedesktop.systemd1` by typed zbus proxies, not the `systemctl` CLI, and only the journal lines still come from `journalctl --user`; amended by [ADR 0015](0015-packaging.md): the packages bundle kanata, and the locate step finds that one first; amended by [ADR 0023](0023-text-presets.md): the app also sends `RequestCurrentLayerInfo`. Partly superseded by [ADR 0029](0029-a-preset-per-keyboard.md): the unit is the template `kanata-gui-kanata@.service`, with a default instance and one per keyboard that has a preset of its own, each with its own config and port.

## Context
The app never reimplements kanata's config language ([AGENTS.md](../../AGENTS.md)) and never runs as root. It needs to validate a config, run kanata, follow the active layer and apply a changed config. Every claim below was checked against the upstream source at the pinned tag v1.12.0 (the reference submodule, `third_party/kanata`; the pin and the version rule are in [docs/kanata.md](../kanata.md)). The files are named in plain text so the check can be repeated: src/main.rs, src/lib.rs, src/main_lib/args.rs, src/tcp_server.rs, src/kanata/mod.rs, src/oskbd/linux.rs, parser/src/cfg/defcfg.rs, parser/src/cfg/mod.rs, parser/src/cfg/cmd.rs and tcp_protocol/src/lib.rs.

## Decision

### The three channels
The app uses exactly these, and parses nothing else kanata prints beyond the one `--version` line the locate step reads (#53) and the diagnostics it shows as plain text.
- **Validate: the CLI.** `kanata --check` exits 0 when the config parses and 1 when it does not (src/main.rs); the diagnostics are shown to the user as text, unparsed. The check that gates an apply runs on the candidate file in the target directory, by path (`--check --cfg <file>`), so `include` and environment variables resolve as they will for the file the unit runs: with `--cfg-stdin` kanata clears its list of config paths and resolves no `include` and no environment variables (src/main.rs, parser/src/cfg/mod.rs new_from_str). `--cfg-stdin` is only for a quick check of an app preset (which has no `include`) without writing a file, never for the gate. A passing check proves the config parses; it does not prove the devices exist or that the keyboard can be grabbed.
- **Run: a systemd user unit.** The app owns a unit named `kanata-gui-kanata.service` that runs kanata on the generated active.kbd (path rules in [ADR 0004](0004-config-ownership.md)). The unit is `Type=notify` (kanata sends READY from src/main.rs, see the countdown below for when), runs kanata with `--no-wait` (otherwise kanata waits for Enter on stdin before exiting; src/main.rs) and has `Restart=on-failure`. The app drives it through the `systemctl --user` and `journalctl --user` CLIs behind a trait in `crates/core` that tests fake; it does not use D-Bus. ExecStart uses absolute paths the app resolves itself: the kanata binary from the locate step (#53), which also checks its version before the unit is written or started ([Minimum version](#minimum-version)), and the XDG directories.
- **Live state and reload: kanata's TCP server.** The port is a command-line argument only (`-p`/`--port`, a port or IP:PORT; src/main_lib/args.rs), not a config option. The app keeps it in its settings and writes it into ExecStart. `core` talks to it with std threads and blocking sockets, no async runtime. One JSON object per message, answered by one JSON line; the server also pushes unrequested lines, so a client reads lines until it sees the one it waits for.

### The port
- The default is 20000 plus the user's UID modulo 10000 (UID 1000 gives 21000). That range is unprivileged and below Linux's default ephemeral range (32768 and up), so an outgoing connection does not take it, and two ordinary users on one machine get different ports.
- The app always passes the address in full as 127.0.0.1:<port>. A bare port also binds to 127.0.0.1 in v1.12.0 (src/lib.rs, SocketAddrWrapper), but the explicit form does not depend on that and is what the unit file shows.
- The port is editable in the settings. A change is a restart ([Reload or restart](#reload-or-restart)).
- Collisions and foreign processes. kanata binds with `TcpListener::bind(...).expect(...)` (src/tcp_server.rs), so a taken port makes kanata panic and the unit fail; the journal then says so. To report it before that, the app connects to the port before it starts the unit. The server's first line on any connection is a `LayerChange` push, and a `Hello` request is answered by `HelloOk` with the version, the protocol number (1) and capability names (src/tcp_server.rs, tcp_protocol/src/lib.rs). The rules:
  - Before start, and only while our unit is inactive, the app probes the port: anything that accepts the connection is not ours, whether it answers `HelloOk` (another user's kanata) or something else or nothing (a foreign process). The app does not start the unit and asks for another port. A restart of an active unit skips the probe (the unit's own kanata holds the port until it stops) and relies on the check after start.
  - After start, the app sends `Hello` and expects `HelloOk` within a timeout, and compares its `version` ([Minimum version](#minimum-version)). Anything else (no answer, not JSON, `Error`) is a foreign process; the app stops the unit and says so. An `Error` reply with the connection closed is also what a kanata that does not know `Hello` (older than 1.11) sends; the locate step should have refused such a binary, so this is a defensive case, reported as a version problem. A taken port that the probe missed makes kanata abort before it sends READY; with `Restart=on-failure` the unit retries until systemd's start limit stops it, so the app reads the failure from the unit state and the journal instead of relying on retries.
  - An answer to `Hello` cannot tell which user's kanata replied. That is why the check before start comes first, and why the port derives from the UID.

### Reload or restart
`Reload` is sent as `{"Reload":{"wait":true,"timeout_ms":5000}}`. The server answers `{"status":"Ok"}` at once, then `ReloadResult{ok}` when the reload finished (src/tcp_server.rs); `timeout_ms` in the result means it timed out, and then `ok` is not about this reload: it is the outcome of the previous one (src/tcp_server.rs), so a timed-out result is unknown and the revert countdown treats it as a failure. kanata applies the reload when no key is held, or after one second at the latest (src/kanata/mod.rs, handle_time_ticks, which holds the one-second fallback).

What a reload does (do_live_reload in src/kanata/mod.rs):
- It re-reads the same file. When the new file does not parse, kanata keeps the old config in memory, logs the error and answers `ok: false`.
- It replaces the whole layout, so the active layer resets to the first deflayer, held keys are cleared, and the server pushes `ConfigFileReload` and `LayerChange` to every client.
- It does not re-read the options that build the input and output devices. In v1.12.0 on Linux these are only applied at startup: linux-dev, linux-dev-names-include, linux-dev-names-exclude, linux-continue-if-no-devs-found, linux-device-detect-mode, linux-output-device-name, linux-output-device-bus-type, linux-use-trackpoint-property and allow-hardware-repeat (the source comments the input-device side as intentional). The options reload does apply include the sequence, dynamic-macro, movemouse, override, log-layer-changes, mouse-movement-key, linux-unicode-* and linux-x11-repeat-delay-rate ones. It does not touch the port, the binary or the command-line flags.

| Change | Mechanism |
|---|---|
| Layers, keys, aliases, macros, fake keys, overrides, sequences, other defcfg options reload applies | `Reload` after the new active.kbd is in place |
| Any option in the device and output list above | `systemctl --user restart` |
| The port, the kanata binary or its version, any other ExecStart argument | rewrite the unit, `daemon-reload`, then restart |
| Any change to a text preset (the app does not parse its defcfg) | restart |
| First start, or the unit is not active | start |

The app generates the defcfg of an app preset, so it knows when a device option changed between the active and the new model, and compares the two values; for a text preset it cannot know, so it restarts. A restart takes kanata's two second startup delay (`--nodelay` removes it, at the risk the help text names) and the keyboard is not remapped meanwhile.

Order of an apply, so a bad config never reaches kanata: write the candidate to a temp file in the target directory, rename it into place as active.kbd only after `--check` on that candidate (by path) passes (atomic, [ADR 0004](0004-config-ownership.md)), then reload or restart. The check comes first because kanata keeps the old config only in memory: a failed reload leaves a broken active.kbd on disk that the next restart would fail on.

A reload the app did not ask for changes what a later plain `Reload` does: `ReloadFile` and the other reload commands move kanata's current-config index, so a foreign `ReloadFile` leaves kanata on that path and a later `Reload` re-reads it. The app listens for `ConfigFileReload`; unless the last one it saw was one it expected, it restarts instead of reloading.

kanata's protocol cannot be asked which file it runs, and `ConfigFileReload` only announces a reload. So the session also reads the command line of the unit's process once per process, from `/proc/<pid>/cmdline` (`--cfg`, `-c`, in their `=` and attached forms): a config other than active.kbd, or none at all (kanata then looks for its own default), counts like a reload from elsewhere, and the next apply restarts. A command line that cannot be read leaves the answer unknown and is read again at the next poll. In a Flatpak the unit's pid is the host's and `/proc` is the sandbox's, so nothing is read there. A reload that happened before the app started is invisible: the app learns of reloads only while it listens. Whether the previous active.kbd was the app's own is not read from its text: the session records the kind of the preset it started or applied, and while kanata runs what an earlier run of the app started that is unknown, so the first apply restarts.

What the revert countdown (#21) does in each case. The app keeps the previous generated text before the apply, and the countdown runs in the app, not in kanata.
- Reload class: the new config is live while the countdown runs. When it expires or the user reverts, the app restores the previous text atomically and sends `Reload` again. The layer resets to the first deflayer both ways. A `ReloadResult` with `ok: false` means kanata still runs the old config: no countdown starts, and the app restores the file.
- Restart class: the countdown starts after `systemctl --user restart` returns. READY is sent after kanata's two-second start sleep but before the processing loop's initial release-catching phase of about half a second has finished (src/main.rs, src/kanata/mod.rs), so the remap goes live a little after restart returns; the countdown adds that grace. A revert restores the previous text, and the previous unit file when the port or binary changed, and restarts again. A unit that fails to start reverts at once, without waiting for the countdown.
- A new config that leaves the keyboard unusable cannot be confirmed with it, so the countdown must also work with the mouse, and the emergency exit remains: LCtrl+Space+Escape (src/kanata/mod.rs, check_for_exit). On Linux kanata raises SIGTERM to itself and the signal handler re-runs the default action (src/oskbd/linux.rs), so the process ends by SIGTERM. systemd counts that as a clean stop: the unit ends inactive and `Restart=on-failure` does not bring it back. The app shows the unit as stopped and the user starts it again. `--emergency-exit-code` applies to macOS and Windows only and is not used.

### TCP threat model
The server has no authentication and no encryption. Any process that can connect to the port can send `ChangeLayer`, `ActOnFakeKey`, `SetMouse` and `ReloadFile{path}`, and the reload commands, which load any file kanata can read as the new config (a bad file stays selected: `ReloadFile` appends the path to kanata's list before parsing). It also receives every layer name and, with `RequestCurrentLayerInfo`, the layer's config text.

Mitigations:
- Bind to 127.0.0.1 only, with the UID-derived port, so nothing off the machine reaches it and two users do not share a port.
- The app never generates `danger-enable-cmd`. kanata runs a `cmd` action only when the binary was built with the cmd feature and the loaded config sets danger-enable-cmd (parser/src/cfg/cmd.rs, parser/src/cfg/mod.rs). Without both, a hostile `ReloadFile` can remap keys but cannot run programs. The locate step (#53) can tell a build without the TCP server: its `--help` has no `--port` (the option is compiled in only with the tcp_server feature, src/main_lib/args.rs), and the app refuses such a binary. It cannot tell a cmd-enabled build from a plain one: the cmd feature leaves no trace in `--help` or the version, so that is not detected. The app prefers a kanata built without cmd and says so in its documentation, but does not enforce it.
- v1.12.0 has no option named danger-tcp-allow-keylogging; the server exposes the active layer and its config text, not key events. The app generates no option of that name, and a later kanata that adds one needs this record revisited.
- The app sends only `Hello`, `Reload`, `RequestLayerNames`, `RequestCurrentLayerName` and `ChangeLayer` (and `RequestFakeKeyNames` or `ActOnFakeKey` if a later issue needs them). It never sends `ReloadFile`, `ReloadNext`, `ReloadPrev`, `ReloadNum` or `SetMouse`.
- Version and ownership checks are in [The port](#the-port).

Not mitigated:
- Loopback is not per user. Another local user can connect to this user's port, change its layers, make it load any file it can read, and read its layer text. For an app preset that text is the app's own output; a text preset's text is whatever the user wrote, so secrets do not belong in a .kbd.
- On a machine with a cmd-enabled kanata, a hostile `ReloadFile` of a config that sets danger-enable-cmd runs commands as the user. The app does not detect a cmd-enabled build (see above).
- A local process of the same user can do the same, and much more directly.
- The UID-derived port collides for UIDs that differ by a multiple of 10000, and some UIDs land on well-known ports (22000 Syncthing, 24800 Synergy, 25565 Minecraft, 27017 MongoDB). The pre-start probe catches it, and the port is editable.
- A process can take the port between the pre-start check and kanata's bind; the unit then fails and the journal shows why.
- There is no per-session token; kanata offers none. A Unix socket would remove the exposure and kanata does not offer one in v1.12.0. Using one needs a superseding record.

### Minimum version
- The minimum is the pinned version, kanata::PINNED_VERSION (1.12.0; see [docs/kanata.md](../kanata.md)). The locate step (#53, kanata::locate with Version::minimum()) reads it from `kanata --version` before the unit is written or started, and refuses an older or unparsable binary. The app parses that one line of output and nothing else. Once the unit runs, the `version` of `HelloOk` is compared against the same constant; a lower version stops the unit and reports an unsupported kanata.
- 1.11 is the release that introduced `Hello` and `Reload` with `wait` answered by `ReloadResult` (tcp_protocol/src/lib.rs); it is the floor of what the protocol code needs, not the version the app accepts.
- `Subscribe` is not in v1.12.0 and the app never requires it: `LayerChange` is pushed to every connected client by default, including once on connect and after each reload (src/tcp_server.rs, src/kanata/mod.rs). One connection therefore both asks and follows (#11 and #53).

## Consequences
- Every kanata interaction is a CLI exit code, a unit state or a JSON message from a list this record names; anything else needs a new record.
- A restart is the safe default for anything the app cannot classify, and a reload is an optimisation for the cases it can.
- Reload cannot be made atomic with respect to the file: the order in "Reload or restart" is the only protection.
- Keeping the port in the unit means a port change rewrites the unit and restarts kanata.

## Alternatives
- Run kanata as a child process of the app: it dies with the app and needs the same uinput access; the unit survives the GUI.
- A system unit or running as root: breaks "never run the GUI as root" and needs more privilege than the uinput group and udev rule already give ([AGENTS.md](../../AGENTS.md)).
- D-Bus to systemd: precise, but needs a bindings crate and a bus connection in tests; the CLIs are easy to fake behind a trait.
- Always restart: simple, but it drops the layer state and remaps nothing for the startup delay at every edit.
- Always reload: silently ignores a device change, which the user would see as "applied" but not working.
- A fixed port such as 5829: collides between users on one machine.
- Port 0 or a random port: kanata does not report the port it bound, so the app could not find it.
- Parsing kanata's log for state: brittle across versions; the TCP messages are a typed protocol.
