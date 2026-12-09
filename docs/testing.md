# Testing

The gate is `scripts/check/rust.sh`, run by CI in two images built from `.forgejo/ci.Containerfile`: `base` (no Qt, no KDE, no GTK; `rust.sh shared` checks every crate but the toolkit frontends) and `kde` (the base with Qt and Kirigami; `rust.sh kde` checks the KDE frontend and runs `qmllint`). The `check` job also runs `scripts/check/boundary.sh` ([frontends](frontends.md)) and `scripts/check/scripts.sh`, its breach-injection tests. The dev box's image has both; run the whole gate there with `sh scripts/dev/box sh scripts/check/rust.sh` (no scope). Every tool runs with its full rule set and the tree holds zero findings.

| You are testing | Write | Where |
|---|---|---|
| Logic: parsing the tool's output or config, the model, decisions | A unit test (`#[cfg(test)] mod tests`) | next to the code in `crates/core` |
| Calling the tool (a command, D-Bus, a socket) | A test against a fake that behaves like the tool, behind a trait `core` owns | `crates/core` |
| What the session does over time: kanata's state, the link, the window's orders | A test that starts the `Session` on core's fakes (its `fake` feature) and runs the UI thread itself | `crates/session/src/tests.rs` |
| A feature, from start-up to quit, as a frontend shows it | A scenario: the headless frontend drives the session on the fakes of the session's `fake` feature | `crates/frontend-headless/tests/scenario` |
| A bridge | Nothing beyond the session's and `core`'s tests while it only converts and forwards; if it holds logic, move the logic to the session or `core` | |
| The UI | Run the app in the box and look; `qmllint` catches type and import errors | `crates/frontend-kde/qml` |

No mocking libraries: write a fake that behaves like the real thing.

## Scenarios
Every feature adds its scenario to `crates/frontend-headless/tests/scenario` before a frontend shows it: one test binary (`main.rs` and a module per area) in which the headless frontend, with no toolkit, drives the session from start-up to quit. Assert on typed values, never on string keys. A frontend that cannot do what a scenario does shows the session's contract is incomplete; fix the session.

## Running kanata for real
The tests drive fakes; real kanata cannot run in the dev box (no uinput, no input devices, and the unit runs under the host's systemd). `crates/core/examples/activate.rs` runs the whole path on the host: it activates the active preset (the default one in an empty store), then prints every layer kanata reports until Ctrl+C. Once per machine, give your user uinput access by hand as upstream describes ([setup-linux.md at the pinned tag](https://github.com/jtroo/kanata/blob/v1.12.0/docs/setup-linux.md), then log out and back in) and put the image's kanata on your `PATH`:

```sh
sh scripts/dev/box install -D -m 755 /usr/local/bin/kanata "$HOME/.local/bin/kanata"
```

Then build the example in the box and run it on the host, with the layout of your keyboard (`ansi`, `iso` or `abnt2`) and optionally a preset name:

```sh
sh scripts/dev/box cargo build -p kanata-gui-core --example activate
target/debug/examples/activate iso
systemctl --user stop kanata-gui-kanata.service
```

The keyboard should type as before (the default preset passes every key through) while kanata holds it. The files it leaves are the app's: presets in `~/.config/kanata-gui/presets`, `~/.local/state/kanata-gui/active.kbd` and the unit in `~/.config/systemd/user`.

## Hunting a bug
1. Reproduce it in a failing test in `crates/core`.
2. Fix the code until it passes, and keep the test.

## Kanata TCP fixtures
`crates/core/tests/fixtures/tcp/*.jsonl` are the lines of kanata's TCP protocol that the fake kanata (`crates/core/src/kanata/tcp/fake.rs`) replays and the client's messages are compared with. They are serialised from upstream's own `tcp_protocol` types at the pinned tag, not captured from a running binary: real kanata cannot run in the dev box (no uinput, no input devices). The generator is a separate package, outside the workspace, because a path dependency on the submodule from `crates/core` would make every build need it. It is not part of CI. After moving the pin ([upstream kanata](kanata.md)), regenerate the fixtures and review the diff:

```sh
M=crates/core/tests/fixtures/tcp/generate/Cargo.toml
sh scripts/dev/box cargo run -q --manifest-path $M --locked --target-dir target/fixtures -- crates/core/tests/fixtures/tcp
```

Format and lint the generator with the same rules as the workspace:

```sh
sh scripts/dev/box cargo fmt --manifest-path $M
sh scripts/dev/box cargo clippy --manifest-path $M --locked --target-dir target/fixtures -- -D warnings -W clippy::pedantic
```
