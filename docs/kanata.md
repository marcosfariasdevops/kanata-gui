# Upstream kanata

`third_party/kanata` is [kanata](https://github.com/jtroo/kanata) as a git submodule, pinned to a stable release tag (never a prerelease). It is the reference for what the app does not invent: the TCP protocol (`tcp_protocol/src/lib.rs` there), the config language, the key names (`parser/src/keys/`) and how `--check` behaves. Clone with `git clone --recurse-submodules`, or run `git submodule update --init` in a clone that has it empty.

The pinned tag is the version the app is tested against and the oldest it supports. `crates/core/src/kanata.rs` holds it as `PINNED_VERSION`; the rest of core reads it from there. `kanata::locate` refuses any kanata older than `PINNED_VERSION` (a prerelease of it included). The dev image (`containers/ci.Containerfile`) builds kanata at that tag into `/usr/local/bin`, with its default features (TCP server in, `cmd` out), so `sh scripts/dev/box kanata --version` prints it and tests can run the real binary.

## Moving to a new release

1. `git -C third_party/kanata fetch --tags` and `git -C third_party/kanata checkout v<version>`.
2. Set `PINNED_VERSION` in `crates/core/src/kanata.rs` and the `--branch` tag in `containers/ci.Containerfile`; the changed file gives the images a new tag, which CI builds and the next `scripts/dev/box` uses.
3. Read upstream's changelog for changes to the TCP protocol, the key names or `--check`, and recapture any fixture taken from the binary.
4. `third_party/kanata/parser` is the parser `crates/convert` links, by path ([ADR 0030](adr/0030-convert-text-presets-with-kanata-parser.md)), so it moves with the pin: build `crates/convert`, and fix there what the new parser changed in its API (nothing else in the workspace names it). Regenerate `Cargo.lock` and `packaging/flatpak/cargo-sources.json` (`sh scripts/dev/box sh scripts/package/cargo-sources.sh`) when the parser's dependencies moved, and run `cargo deny --locked check`.
5. `sh scripts/dev/box cargo test --workspace`: the tests in `crates/core/src/kanata.rs` fail while the submodule, the constant and the image disagree.
