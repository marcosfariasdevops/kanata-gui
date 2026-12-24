# 0029: A preset per keyboard: one templated unit, an instance per keyboard and a default one

Status: accepted, 2026-12-09. Supersedes the parts of [ADR 0003](0003-drive-kanata.md) and [ADR 0007](0007-user-unit-and-foreign-kanata.md) that say there is one unit, `kanata-gui-kanata.service`, one active.kbd and one port. Amends [ADR 0004](0004-config-ownership.md) (where the generated configs live), [ADR 0010](0010-settings-and-state.md) (what `settings.toml` and `state.toml` hold; `settings.toml` goes to version 2), [ADR 0012](0012-revert-outlives-the-app.md) and [ADR 0025](0025-keep-from-any-session.md) (the record names its instance and goes to version 2), [ADR 0020](0020-tray-and-desktop-seams.md) (the tray offers presets per instance) and [ADR 0023](0023-text-presets.md) (a text preset cannot run while a keyboard is claimed). Builds on [ADR 0008](0008-session-and-frontends.md) (the session holds the states) and [ADR 0022](0022-kept-presets.md) (the kept presets). #45 asked for it.

## Context
kanata runs as one user unit on one generated active.kbd with one TCP port ([ADR 0003](0003-drive-kanata.md), [ADR 0007](0007-user-unit-and-foreign-kanata.md)); the session follows one link, one live layer and one revert countdown ([ADR 0008](0008-session-and-frontends.md), [ADR 0012](0012-revert-outlives-the-app.md)). #45 asks for a different preset on each keyboard: one kanata process per keyboard.

What kanata allows, checked at the pinned v1.12.0 (src/main_lib/args.rs, parser/src/cfg/mod.rs, parser/src/cfg/defcfg.rs, src/oskbd/linux.rs):
- Which devices a kanata reads is set only in `defcfg`: `linux-dev` (paths), `linux-dev-names-include` and `linux-dev-names-exclude` (names). No command-line flag selects a device, and a config has at most one `defcfg`. These options are read at start only; a reload ignores them ([ADR 0003](0003-drive-kanata.md)).
- With names, kanata enumerates `/dev/input` and keeps a device whose name equals an included one (the keyboard-or-mouse test is skipped for an included name) and drops one whose name equals an excluded one. It watches `/dev/input` and takes a matching device that appears later. With no device found it exits, unless `linux-continue-if-no-devs-found yes`.
- It grabs each device exclusively. A device another kanata already grabbed fails to register, with a warning, and the second kanata runs without it: whichever starts first wins. Nothing in kanata stops two processes from claiming one keyboard; the app has to.
- Every kanata's output device is named `kanata` (`linux-output-device-name`'s default, which the generator never changes), and discovery skips that name, so one instance does not read another's output.

The app already names keyboards the way kanata's names options do: #31's keyboards to leave alone are names from `/proc/bus/input/devices`, written as `linux-dev-names-exclude` (crates/core/src/devices.rs, crates/core/src/kbd.rs).

## Decision

### Instances
- The unit becomes the template `kanata-gui-kanata@.service`, in the same directory and written the same way as the unit was ([ADR 0007](0007-user-unit-and-foreign-kanata.md)): atomic, 0644, the same restart policy and `WantedBy=default.target`.
- There is always the **default instance**, `kanata-gui-kanata@default.service`, which runs on every keyboard that has no preset of its own. A keyboard given a preset of its own is **claimed** and gets an instance named by a number the app allocates at the claim, `kanata-gui-kanata@1.service`, `@2` and so on. A number is not reused while its claim exists. A number, not the keyboard's name, names the unit: a name is untrusted text of any length ([crates/core/src/devices.rs](../../crates/core/src/devices.rs)) and would need systemd's escaping in every unit name, journal query and log line.
- `ExecStart` is the kanata binary, `--cfg <state dir>/active@%i.kbd --port 127.0.0.1:${KANATA_GUI_PORT} --no-wait`. The binary and the state directory are absolute, as before. The port is the one value that differs and that `%i` cannot carry, so each instance has a drop-in, `kanata-gui-kanata@<i>.service.d/port.conf` beside the template, holding `Environment=KANATA_GUI_PORT=<port>`. A binary change rewrites the template and restarts every running instance; a port change rewrites one drop-in and restarts that instance. The reload decision stays systemd's `NeedDaemonReload`, read per instance.
- Each instance has its own generated config, `$XDG_STATE_HOME/kanata-gui/active@<i>.kbd`, with the modes and atomic writes of [ADR 0004](0004-config-ownership.md).

### Devices
- A keyboard is claimed by its name, exactly as the kernel reports it, as #31 already does. Its instance's `defcfg` has `linux-dev-names-include` with that one name and `linux-continue-if-no-devs-found yes`, so the instance runs while the keyboard is unplugged and takes it when it comes back. The preset's own keyboards to leave alone do not apply to a keyboard's instance.
- The default instance's `defcfg` has `linux-dev-names-exclude` with the preset's keyboards to leave alone and every claimed name, and, while any keyboard is claimed, `linux-continue-if-no-devs-found yes`: with every keyboard claimed it has none to read and must not fail.
- The generated `defcfg` of each instance is its preset's, with the device options above added. #48's named options and raw list (#256) are the preset's and are written in every instance that runs it, except what the device options above set: a preset's `linux-continue-if-no-devs-found` is overridden where the instance needs it, and the device options stay the generator's, which #256's raw list already refuses.
- `linux-dev` is not used. An event device's path (`/dev/input/eventN`) changes between boots and plugs, and the stable links under `/dev/input/by-id` are missing for many built-in keyboards; the names are what the app already shows and stores.
- No two instances claim one keyboard. A name is in at most one claim: the session refuses a second claim of it, and a `settings.toml` with one name in two claims is a file the app cannot trust ([ADR 0010](0010-settings-and-state.md)). Before an instance's config replaces its active file, core checks the device options of every instance's generated config against each other, so a bug in the generator cannot start two kanatas on one keyboard either.
- Two connected keyboards with the same name are one keyboard to the app and to kanata: a claim takes both. The settings show how many devices a name stands for.
- An included name skips kanata's keyboard-or-mouse test (`is_input_device` in src/oskbd/linux.rs, which discovery applies only when no include list is set). A claim therefore grabs every input node with that name, a mouse or a consumer-control node among them, which is common for a wireless receiver that shows one name for its keyboard and its mouse. The pointer of such a node still moves, since kanata passes on what it does not remap, but it now goes through the keyboard's kanata. The settings' row of a claimed name lists the kinds of node it stands for (keyboard, mouse, other), read from the same `/proc/bus/input/devices` entries, and says before the claim that each of them goes to the keyboard's own kanata.
- A keyboard's own preset and the default instance's preset, while a keyboard is claimed, are **app presets**. The app writes their `defcfg`; it neither parses nor rewrites a text preset ([ADR 0023](0023-text-presets.md)), so it could not add the include or the exclude to one, and a second `defcfg` is a parse error. The session refuses a claim while the default instance runs a text preset, and a text preset for the default instance while a keyboard is claimed, and says why; converting the text preset ([ADR 0030](0030-convert-text-presets-with-kanata-parser.md)) is the way out.

### Ports
- The default instance keeps the port of [ADR 0003](0003-drive-kanata.md): the `port` setting, or 20000 plus the UID modulo 10000.
- A claim allocates its instance's port: the first port counting up from the default instance's, below 32768, that no other instance of ours has and that nothing accepts a connection on at that moment. It is remembered with the claim in `settings.toml` and kept until the claim is released.
- Each instance's port gets [ADR 0003](0003-drive-kanata.md)'s probe before a start and `Hello` after it. A port taken later is reported for that instance, which does not start, and its row in the settings takes another port, as the default's does.
- A keyboard's port can be another user's default port (their UID is ours plus the offset). The probe catches it, as it catches the collisions ADR 0003 already accepts.

### What the user changes, and what is on trial
- **A claim** changes which process reads a keyboard, not what the keyboard does: the new instance starts on the preset the default instance runs, and the default instance restarts with the name excluded (a device option, so a restart, [ADR 0003](0003-drive-kanata.md)). Neither is put on trial. Both configs pass `kanata --check` before either is written, as for any apply. A failed start of the new instance is reported on its row and releases the claim, which restarts the default instance with the keyboard back.
- **Releasing a claim** stops and disables the instance, removes its drop-in and active file, and restarts the default instance without the exclusion. Deleting a keyboard's claim from the settings by hand is a release at the next start.
- **A switch or an edit** of a keyboard's preset is a switch or an apply on that instance alone, on trial as [ADR 0012](0012-revert-outlives-the-app.md) says, by a reload or a restart of that instance only. The other instances are not touched.
- **No claim, release or binary change while a change is on trial.** Each of them rewrites the default instance's active file or every instance's unit; a revert of a change on trial would then put back a file written before it, the default instance's without the new exclusion, and two kanatas would grab one keyboard. The session refuses them while a revert record exists and says to answer the countdown first.
- **The kanata binary is not a trial change.** It is in the shared template, so a change of it restarts every running instance, and one record names one instance. Choosing another binary is a setting: locate checks its version ([ADR 0003](0003-drive-kanata.md)), the template is rewritten and every running instance restarts, with no countdown, since every config stays as it was. A port change, in one instance's drop-in, stays that instance's.
- **One change on trial at a time**, across all instances: an apply on any instance is refused while a record is pending, as ADR 0012 already refuses a second apply. The window shows one countdown, the tray one question at most, and the record stays one file.

### Start, stop and login
- Start and Stop act on every instance: the remapper is on or off as a whole. The keyboard page shows each instance's state, and a failed instance can be started again from it.
- "Starts at login" enables or disables every instance together (`enable kanata-gui-kanata@<i>.service` per instance); a claim enables its instance when the default is enabled.
- Another kanata ([ADR 0007](0007-user-unit-and-foreign-kanata.md)): our units are every `kanata-gui-kanata@*.service` (and, until the migration below ran, the old `kanata-gui-kanata.service`); the cgroup test matches the template's prefix.

### The revert record
- One record, one lock and one timer, as [ADR 0012](0012-revert-outlives-the-app.md) has them. The record gains `instance`, and its unit backup is that instance's drop-in, the one unit file an apply can change now that the binary is not a trial change. `kanata-gui-ctl revert` restores that instance's active file and drop-in, puts back that instance's preset in `state.toml`, and brings back that instance only.
- The record goes to `version = 2`: a revert by an older `kanata-gui-ctl` would restart the old unit's name. The two come from one package version ([ADR 0009](0009-frontend-identity.md)), so this only matters for a record left across an upgrade, and ctl keeps reading a version 1 record as the old unit's.

### Settings and state
- `settings.toml` goes to `version = 2` ([ADR 0010](0010-settings-and-state.md)): it gains `[[keyboards]]`, each with `name` (the device name), `instance` (its number) and `port`. The migration from 1 adds an empty list. An older app refuses the newer file and runs on its defaults, as ADR 0010 has it.
- `state.toml` keeps `active_preset` for the default instance and gains `[instances]`, a table from an instance's number to the preset it last ran. The version stays 1, as [ADR 0022](0022-kept-presets.md) reasoned for `kept`: an older reader ignores the table.
- `kept` stays one list: a preset kept on one keyboard is offered from the tray for any.

### Migration from the single unit
At the first start of a build with this record, the session finds `kanata-gui-kanata.service`. A revert record pending then is one of the old unit's: the session shows its countdown under the old names and the migration waits. It runs at the next start of the session after that record is answered (Keep, Revert or the timer), or at once when the same session sees the record go. It:
1. reads whether the old unit is enabled and active;
2. copies active.kbd to active@default.kbd (the old file stays), and writes the template and the default instance's drop-in with the old port;
3. runs `daemon-reload`, enables the default instance when the old unit was enabled, stops the old unit and starts the default instance when the old one was active, then disables the old unit;
4. last, removes the old unit file, runs `daemon-reload` again and removes active.kbd.

Each step checks what is already done, and the next start runs the rest after a crash. Until the last step the old unit file and its config are both in place, and the new instance's config exists before it is enabled, so no step leaves an enabled unit without its config. The user sees no question: nothing they chose changes.

### The session and the frontends
- A typed instance id crosses the seam: the default instance or a keyboard's number. The connection state, the live layer, the changes on trial and the outcome of a start, a switch or an apply each carry it. The session runs one TCP link per running instance on its own thread, with the reconnect rules of [ADR 0003](0003-drive-kanata.md).
- The window shows one instance at a time, chosen by a session command, as it shows one preset; the keyboard view, the preset list's active mark and the layer tabs are those of the shown instance. The session decides what a command acts on: the shown instance, or the one an event names.
- The keyboards and their claims are a section of the settings: the connected keyboards, each with its claim and its port, and the keyboards claimed but not connected. Which instance the window shows is a selector above the keyboard view, present only when a keyboard is claimed: a machine with one preset for every keyboard looks as it does today.
- The tray ([ADR 0020](0020-tray-and-desktop-seams.md)) shows the worst state of the instances and offers, per instance, its active preset and the kept ones; a switch from it names its instance. The global shortcuts act on the default instance; shortcuts for a keyboard of its own are later work.
- The words are core's messages ([ADR 0011](0011-user-facing-text-in-core.md)); a keyboard's name, like a preset's, is shown as it is.

### What changes in the code
- crates/core/src/service/unit.rs: `UNIT_NAME` becomes the template's name and a function of an instance; the template text, the drop-in and their writer. `Service` acts on one instance.
- crates/core/src/activate.rs and crates/core/src/apply.rs: the active file, the port and the unit are an instance's; the apply compares the device options of that instance's old and new config, and a claim or a release is restart-class for the default instance.
- crates/core/src/kbd.rs: the include, the exclude of the claimed names and `linux-continue-if-no-devs-found`; crates/core/src/devices.rs: the rows know a name's claim.
- crates/core/src/revert.rs, crates/core/src/service/timer.rs and crates/ctl: the record's `instance` and unit files, version 2, and the version 1 path.
- crates/core/src/conflict.rs and crates/core/src/sandbox.rs: our units by prefix; the journal per instance.
- crates/core/src/settings.rs: the claims, version 2 and its migration; the instances in `State`.
- crates/session: the instance id in its commands and events, a link and a poll per instance, the shown instance, the migration, the tray's state over every instance.
- crates/frontend-kde and crates/frontend-headless: the selector, the keyboards section and a scenario with two instances; [docs/frontends.md](../frontends.md) and the fakes in [docs/testing.md](../testing.md).

## Consequences
- Each keyboard runs its own kanata, so a keyboard's preset, layer and reload never disturb another's. Each instance costs a process, a port and a TCP link.
- A text preset can run only while no keyboard is claimed; with a claim, every instance runs an app preset.
- A claim restarts the default instance, so the other keyboards are not remapped for kanata's two second start.
- Keyboards are told apart by name only: two identical keyboards cannot have different presets.
- The tests against the fakes run two instances on different presets, switch one without touching the other, and refuse two claims of one keyboard; a manual check with two keyboards covers the grab.

## Alternatives considered
- **One kanata with `definputdevices` and a layer per device:** one process, but a preset would then be a function of the device inside one config, and the model has no such notion; two presets could not be applied, kept or reverted on their own.
- **A unit file per instance with the port in it, no template:** works, but a binary change would rewrite every file, and the issue and systemd both offer the template for this.
- **The port as the instance name (`kanata-gui-kanata@21001.service`):** no drop-in, but a port change would rename the unit and lose its journal and enablement.
- **The keyboard's escaped name as the instance name:** readable in `systemctl`, but an untrusted string in every unit name, and a rename of the device's name would orphan the unit.
- **`linux-dev` with `/dev/input/by-id` paths:** tells identical keyboards apart, but many built-in keyboards have no such link, and the app shows and stores names already.
- **A countdown for a claim:** a claim keeps every key doing what it did; a countdown would ask about a change the user cannot feel.
- **A record and a timer per instance, several changes on trial at once:** possible, but two countdowns in one window and two questions in a tray menu are harder to answer than "keep or revert first".
