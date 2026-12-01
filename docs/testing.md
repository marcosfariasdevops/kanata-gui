# Testing

The gate is `scripts/check/rust.sh`, run by CI in the dev box's image; run it with `sh scripts/dev/box sh scripts/check/rust.sh`. Every tool runs with its full rule set and the tree holds zero findings.

| You are testing | Write | Where |
|---|---|---|
| Logic: parsing the tool's output or config, the model, decisions | A unit test (`#[cfg(test)] mod tests`) | next to the code in `crates/core` |
| Calling the tool (a command, D-Bus, a socket) | A test against a fake that behaves like the tool, behind a trait `core` owns | `crates/core` |
| A bridge | Nothing beyond `core`'s tests while it only converts and forwards; if it holds logic, move the logic to `core` | |
| The UI | Run the app in the box and look; `qmllint` catches type and import errors | `crates/app/qml` |

No mocking libraries: write a fake that behaves like the real thing.

## Hunting a bug
1. Reproduce it in a failing test in `crates/core`.
2. Fix the code until it passes, and keep the test.

## Kanata TCP fixtures
`crates/core/tests/fixtures/tcp/*.jsonl` are the lines of kanata's TCP protocol that the fake kanata (`crates/core/src/kanata/tcp/fake.rs`) replays and the client's messages are compared with. Real kanata cannot run in the dev box (no uinput, no input devices), so they are not captured: a throwaway program serialises upstream's own types from `third_party/kanata/tcp_protocol` at the pinned tag. Regenerate them after moving the pin ([upstream kanata](kanata.md)):

```sh
sh scripts/dev/box cargo run -q --manifest-path crates/core/tests/fixtures/tcp/generate/Cargo.toml --target-dir target/fixtures -- crates/core/tests/fixtures/tcp
```
