# 0008: The logic is shared crates behind one session, frontends are thin, and one has no toolkit

Status: accepted, 2026-12-08. Amends [ADR 0002](0002-stack.md) (the workspace layout; the stack becomes the KDE frontend's; `main` creates a `QApplication`) and, in one point, [ADR 0003](0003-drive-kanata.md) (the threads that drive kanata belong to the session); amended by [ADR 0020](0020-tray-and-desktop-seams.md): the desktop's parts are four more, tray, notifier, autostart and shortcuts. Builds on [ADR 0007](0007-user-unit-and-foreign-kanata.md) (the unit's states are the session's input). Its siblings are [ADR 0009](0009-frontend-identity.md) (each frontend its own application), [ADR 0010](0010-settings-and-state.md) (settings and state), [ADR 0011](0011-user-facing-text-in-core.md) (text) and [ADR 0013](0013-desktop-integrations.md) (the desktop seams). #91 asked for it.

## Context
[ADR 0002](0002-stack.md) fixes two crates: `crates/core` with no Qt and crates/app with the bridges, the QML and `main`. crates/app is still the scaffold, so a rule about what may live in it costs nothing now.

usbguard-gui, the same author's app on the same stack, started the same way and paid for it. Its ADR 0024 and issues #213, #240 and #253 there record that its single app crate came to hold the connection thread, the timers, the rules for the tray, notifications, close and quit, and values passed as JSON and string keys. Moving them into a session crate took about 30 commits. About 90 more refactors followed, because decisions kept leaking into the QML and had to move down once a second frontend (GNOME) needed them. Its #294 and #350 later removed the JSON and string keys between layers.

kanata-gui will have more than one frontend: KDE and a headless one now, GNOME after the first release (#105). A rule that lives in QML is a rule the next frontend must write again, and one it can get wrong. The rules that matter most here are the ones about a remapper that holds the user's keyboard: when the app starts, restarts or stops kanata, what happens to the window when the app closes, and what the user is told when the unit fails.

## Decision

### The crates
| Crate | Holds | Toolkit |
|---|---|---|
| `crates/core` | kanata (locating it, the version, `--check`), presets, the unit, the TCP client, the file formats, the text ([ADR 0011](0011-user-facing-text-in-core.md)) and the pure decisions, returned as typed values | none |
| crates/session (new) | The Session a frontend starts: its threads and clocks, the state machine of kanata's unit and TCP link, the rules for tray, notifications, close and quit, and the desktop seams ([ADR 0013](0013-desktop-integrations.md)) | none |
| crates/frontend-kde (new; crates/app becomes it) | The CXX-Qt bridges and the QML. They only convert and forward | Qt, Kirigami |
| crates/frontend-headless (new) | A frontend with no toolkit, driven by scenario tests; never packaged | none |
| crates/frontend-gnome (later, M7, #105) | A GTK 4 and libadwaita frontend | GTK |

- **Whatever any frontend would need is in the shared crates** (`core` and the session). A frontend holds its widgets, its bindings and what is specific to its toolkit: windows, pages, dialogs, the file chooser (a chosen file reaches the session as a path), its style, and how a date or a clock time reads (the shared code hands a time as a value). It parses nothing, decides nothing about kanata or the unit, runs no program, starts no thread and reads no file the shared code owns.
- **Two shared crates, not one.** `core` is what could be linked by a tool that has no frontend (the examples and, if needed, a command line); the session is what only a frontend needs. The session depends on `core`; `core` never depends on the session.
- crates/frontend-kde replaces crates/app. The package name and the app id are [ADR 0009](0009-frontend-identity.md)'s.

### The session
- **One object.** A frontend starts the session once and then only talks to it. It takes commands and gives typed events. The commands are methods of `Session`: start, stop and restart kanata, apply a preset, save a preset, change a setting, the window was shown, hidden, closed or focused, Quit was chosen and confirmed. A chosen file reaches the session as a path.
- **Threads and clocks are the session's.** It owns the thread that polls the unit, the TCP connection and its reconnects, the timers (the revert's countdown, [ADR 0012](0012-revert-outlives-the-app.md); the wait for kanata's start limit, [ADR 0007](0007-user-unit-and-foreign-kanata.md)) and the writer of the app's files. None needs a call from the UI to keep going. Whether a revert survives the app is [ADR 0012](0012-revert-outlives-the-app.md)'s, not the session's.
- **The state machine of kanata's unit and TCP link is the session's.** The states of [ADR 0007](0007-user-unit-and-foreign-kanata.md) (not installed, broken, starting, running, stopping, stopped, failed) and the checks of [ADR 0003](0003-drive-kanata.md) (the port probe, `Hello`, the version, a foreign process on the port) become one connection state the session sends; a frontend never combines unit and socket facts itself.
- **The rules behind the seams are the session's.** What the status icon shows, which notification an event gives and what its buttons do, when the window may close without the app quitting, what Quit asks, what an autostarted app does without a status icon: the session decides and tells the frontend what to do in the frontend's terms. The seams to the desktop are [ADR 0013](0013-desktop-integrations.md)'s.

### The seam
`Session::start(parts, ui, handler)`:
- **`ui`** runs a job on the frontend's UI thread: a Qt queued call in the KDE frontend, a glib invoke in the GNOME one, a channel in tests. Every event reaches the frontend's `handler` through it, in the order the session made them. This is the one thing a frontend gives the session for threads.
- **Events are one typed `Event` enum; commands are methods.** The events are the connection state, the presets and the active preset, the live layer, the settings, the outcome of each request and the orders for the window.
- **Order tells the frontend what to do with its window**: show, hide, raise with an activation token, ask to confirm Quit, quit with an exit code. The frontend obeys the order; the rules behind it are the session's.
- **No JSON and no string keys between layers.** A value that crosses is a Rust type. A frontend that needs a name for one (QML cannot match a Rust enum) turns it into a name of its own at its edge, in its own crate. usbguard-gui removed such keys later (#294, #350 there); here they are never introduced. The shared crates name a value only for themselves, for the logs.

### Injection
`Parts` is what the session is given and what tests replace. It holds the fakes' places:
- the systemd user manager and the journal reader: core's `Systemd` trait, implemented over `org.freedesktop.systemd1` with `journalctl --user` for the journal lines ([ADR 0013](0013-desktop-integrations.md)),
- the kanata binary (where it is and what its `--version` and `--check` answer),
- the TCP connector (a real socket or a fake kanata that replays the fixtures in [docs/testing.md](../testing.md)),
- the clock, so a countdown is a test that does not wait,
- the directories (config, state, data), so a test runs in a temporary tree,
- the desktop's parts ([ADR 0013](0013-desktop-integrations.md)); a part left out is not there.

The production `Parts` is built by one function in the session, which the KDE frontend calls. The traits are `core`'s where `core` already has them ([docs/testing.md](../testing.md): a fake that behaves like the tool, behind a trait `core` owns); the session adds the ones that are its own (the clock, the directories, the desktop).

### Threads
std threads and blocking sockets, as in [ADR 0003](0003-drive-kanata.md). No async runtime in the shared crates. The TCP client stays in `core` and is blocking; the session runs it on its own thread. The D-Bus clients, systemd's and the desktop's, use zbus 6 under [ADR 0013](0013-desktop-integrations.md)'s rules: one zbus major, no tokio, blocking proxies on the session's threads behind synchronous traits, so no runtime reaches the session's public interface.

### The headless frontend and the contract
- crates/frontend-headless is the smallest thing that implements what a frontend must: the UI-thread closure (a channel), fake desktop parts, a window that is shown or hidden. A scenario test drives the session from start to quit against a fake unit and a fake kanata. It is the proof that the contract is complete without a toolkit, and what a new frontend copies first.
- It builds and runs in an image with no Qt and no GTK. The scenario passing there is an exit criterion of M0 (#90).
- [docs/frontends.md](../frontends.md) says what a frontend provides and what it gets. `AGENTS.md` points to it. #100 checks the boundary in both directions: the shared crates build with no Qt or GTK in their dependency tree, and a frontend crate uses no thread, no process spawn, no socket and no file under the app's directories. The dependency list and a script in `scripts/check` hold it, not a convention.

### Qt application type
`main` of the KDE frontend creates a `QApplication` (Qt Widgets) from the start, not a `QGuiApplication`. Plasma's platform theme selects the `org.kde.desktop` QtQuick Controls style only for a `QApplication`, and that style draws with `QStyle`; with a `QGuiApplication` the app runs with Breeze's QQC2 style or Fusion and does not look like the other KDE apps. This is usbguard-gui's ADR 0018, which it learned after the fact. The scaffold's crates/app/src/main.rs still creates a `QGuiApplication`; #97 changes it.

Spike, whether it is available at our version: `cxx-qt-lib-extras` 0.10.0 (published 2026-08-24, not yanked, Rust 1.85, same minor as the `cxx-qt` 0.10 in the workspace) provides `QApplication`. The UI still draws no widgets of its own: it is Kirigami and QtQuick Controls. Qt Widgets becomes a build and a runtime dependency of the KDE frontend's packages ([ADR 0015](0015-packaging.md)).

### Icons outside Plasma
The KDE HIG asks a Qt app to call `KIconTheme::initTheme()`, which needs KF6IconThemes. The frontend does not link it: `platform.cpp` sets Breeze as Qt's fallback icon theme (`QIcon::setFallbackThemeName`), so an icon the current theme (Adwaita under GNOME) lacks is taken from Breeze, which the package depends on and the Flatpak runtime ships. The fallback has no effect where Breeze is missing, and a dependency stays out of [ADR 0015](0015-packaging.md)'s list. #133 decided it.

## Consequences
- The scaffold's crates/app is renamed and split by #97, then #98 (the session), #99 (the headless frontend) and #100 (the boundary check). Until the session exists, nothing new is put in the bridges beyond conversion.
- A new frontend is a crate, an entry in the packaging and CI lists, and an implementation of the UI-thread closure. What it finds missing in the session is a gap in the shared crates, added there and to the headless scenario.
- A decision that a QML file would hold (a timer, a state, a string key) is a review finding: move it to the session.
- Tests of the rules need no toolkit and no systemd: they run in the headless frontend's image and in `core` and the session's own tests.
- ADR 0002's claim that `core` holds "nearly all tests" now splits: the rules about the unit, the link and the window are tested in the session.
- One more crate and one more seam to keep consistent; the cost is paid once, against usbguard-gui's roughly 120 commits of later moves.

## Alternatives considered
- Keep one app crate and extract later: this is what usbguard-gui did and measured.
- The session inside `core`: one crate fewer, but `core` would then carry the desktop clients and the threads for tools that only want the logic. A separate crate keeps `core` free of them.
- Events as JSON or string keys, the form QML consumes easily: the shared code would then be written for one toolkit and checked by nothing. Typed values are checked by the compiler.
- An async runtime in the shared crates: [ADR 0003](0003-drive-kanata.md) chose threads and blocking sockets for a handful of connections; a runtime would enter every frontend's tree and test.
- `QGuiApplication` with `QT_QUICK_CONTROLS_STYLE=org.kde.desktop` forced: the style fails to draw without a `QApplication`.
