# Frontends

A frontend is the toolkit's side of the app: windows, pages, dialogs, bindings and its toolkit's style. Everything else is in the shared crates ([ADR 0008](adr/0008-session-and-frontends.md)): `crates/core` (no toolkit: kanata, presets, the unit, the TCP client, the file formats, the text and the pure decisions) and `crates/session` (what only a frontend needs: threads, clocks, the state of kanata's unit and link, and the rules for tray, notifications, close and quit). This is the contract between them. `scripts/check/boundary.sh` holds the boundary in CI.

| Crate | What |
|---|---|
| `crates/frontend-kde` | The KDE app: CXX-Qt bridges, the Kirigami QML, the `App` that runs them (a library, so the smoke test runs it on the fakes), `main` |
| `crates/frontend-headless` | A frontend with no toolkit, driven by scenario tests; never packaged |
| `crates/frontend-gnome` | The GNOME app: gtk4-rs and libadwaita-rs widgets from Blueprint templates, the `App` that runs them (a library, so its smoke test runs it on the fakes), `main` ([ADR 0031](adr/0031-gnome-frontend-stack.md)) |

## What a frontend provides
- **Its identity**: its app id, its binary and the name of its XDG directories ([ADR 0009](adr/0009-frontend-identity.md)). Each frontend is its own desktop application.
- **A way to run a closure on its UI thread**: the `ui` argument of `Session::start` (Qt's queued call in the KDE frontend, `glib::MainContext::invoke` in the GNOME one, a channel in the headless one). Every event reaches the frontend's handler through it.
- **The desktop's parts** it has, behind the seams ([ADR 0013](adr/0013-desktop-integrations.md)). A part left out is not there.
- **Its single instance**: `main` claims its app id with `claim_session` before anything else starts ([ADR 0009](adr/0009-frontend-identity.md)). A second launch is told so and exits; the first hands the name to `Session::serve` once the session runs. With no session bus, or an owner that does not answer, the app runs anyway and says so on stderr. The toolkit application stays non-unique.
- **What happens to its window**, reported to the session: shown, hidden, closed, focused; Quit chosen and confirmed; its size and whether it is maximized, before it closes or quits, which the session keeps in the frontend's own `state.toml` ([ADR 0010](adr/0010-settings-and-state.md)).
- **The user's commands**, as calls on `Session`: start, stop, restart, show a layer of the active preset and change a key of it, change its settings (`process-unmapped-keys`, the keyboards to leave alone, the tap-hold and one-shot timings, the mouse wheel and pointer values), add, rename, move or delete a layer, show another preset and make (empty, or from a template), copy, rename, delete, import or export presets, apply the changes on trial and answer the countdown with Keep or Revert, or discard them ([ADR 0012](adr/0012-revert-outlives-the-app.md)), change a setting, give a keyboard a preset of its own or take it away, pick the preset such a keyboard runs, show its kanata in the window and start it again after it failed ([ADR 0029](adr/0029-a-preset-per-keyboard.md)). A chosen file reaches the session as a path. A frontend sends what the user chose and never the step that follows an answer.

## What a frontend gets
- Typed `Event`s on its UI thread: the connection state (the unit and the TCP link as one), the presets with the active and the shown one marked, the live layer, the settings, the keyboard view (each key's rectangles, label, kanata name, action on the shown layer, whether that layer leaves it transparent and arrow-key neighbours; what the key edit panel offers on the shown layer, which `core::key_edit::Panel` turns into the action `Session::set_key` takes, or the change `Session::change_chord` and `Session::change_sequence` take for a chord or a leader sequence; the tabs of the preset's layers, each with whether it is kanata's active layer, what it offers and the question a delete asks), the settings of the preset with the machine's keyboards, the keyboards with a preset of their own (each with what a claim of its name takes, its kanata’s preset and port, and whether that kanata runs), the first-run checks (each with whether it passes, its words and what it offers; sent before the window first shows, so the frontend knows whether its main page waits), the outcome of each request, where the recording of a macro stands (kanata stops while the window reads the keys, [ADR 0039](adr/0039-record-macros-with-kanata-paused.md)), and the orders for the window.
- An order says what to do with the window or the app: restore its size before it first shows, show, hide, raise with an activation token, ask to confirm Quit, quit with an exit code. The frontend obeys it; the rules behind it are the session's.
- Messages finished, from the one catalog ([ADR 0011](adr/0011-user-facing-text-in-core.md)). A time is a value; how a date or a clock time reads is the frontend's.
- Answers to what a page asks, decided in the shared crates and never in a bridge or a page: what an action offers now, what a state says, what is asked before a risky change. A frontend turns them into widgets and holds only what its toolkit needs, such as which dialog is open.
- The diagnostic report on request (`Session::diagnostics`, `Event::Diagnostics`): finished English text, assembled in `core::diagnostics`, that the frontend puts on the clipboard. The log is the session's too: lines on stderr, filtered by `KANATA_GUI_LOG` (`error`, `warn`, `info` by default, `debug`); a frontend calls `init_logging` first in `main` and writes no log file.
- Enums, not string keys. A frontend that needs a name for one (QML cannot match a Rust enum) turns it into a name of its own at its edge.

## What a frontend does not do
- Parse kanata's output or config, run `kanata` or `journalctl`, or call systemd.
- Open a socket or a bus connection, or start a thread, a timer that carries a rule, or an executor.
- Read or write a file the shared code owns: the presets, the unit, the settings and the state.
- Decide what the user is told outside the window, or when the window closes or the app quits.
- Hold a sentence ([ADR 0011](adr/0011-user-facing-text-in-core.md)).

## How it is checked
- The shared crates build and test with no Qt and no GTK in their dependency tree, in the CI image with no toolkit (`base`, see [testing](testing.md)). `scripts/check/boundary.sh` fails on a toolkit crate (CXX-Qt, Qt, GTK, GLib, GIO, GDK, libadwaita) in the tree of `core`, the session or the headless frontend.
- A frontend crate depends on the session and its toolkit. `boundary.sh` fails on a D-Bus, executor or async crate among its dependencies, and on a thread, a spawned process, file I/O, a socket, a D-Bus call or a timer in its sources (Rust, C++ and a QML `Timer`). The headless frontend is held to the same rules except `Instant`: its UI thread waits for events with a deadline.
- It also fails on a command of the session that a frontend with a toolkit calls and no step of the headless scenario calls.
- `scripts/check/scripts.sh` tests the script: it injects each kind of breach into a copy of the tree and expects `boundary.sh` to fail with its message.
- The headless frontend drives the session from start to quit against a fake unit and a fake kanata, in an image with no toolkit. It is what a new frontend copies first.
